//! Password protection for the exported web page.
//!
//! A plain file has no server to ask for a password, so the page is encrypted
//! instead (AES-256-GCM, key from PBKDF2) and unlocks itself in the browser.
//! Without the password there is nothing in the file to read.

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::{pbkdf2, rand};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// Slows down guessing; unlocking takes well under a second.
const ROUNDS: u32 = 600_000;

/// `html` as it is without a password, otherwise locked behind it.
pub fn protect(html: String, password: &str) -> Result<String, String> {
    if password.is_empty() {
        return Ok(html);
    }
    let failed = |_| "The page could not be encrypted.".to_string();
    let (mut salt, mut iv) = ([0u8; 16], [0u8; 12]);
    rand::fill(&mut salt).map_err(failed)?;
    rand::fill(&mut iv).map_err(failed)?;
    let mut body = html.into_bytes();
    key(password, &salt)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut body)
        .map_err(failed)?;
    Ok(PAGE
        .replace("{ROUNDS}", &ROUNDS.to_string())
        .replace("{SALT}", &STANDARD.encode(salt))
        .replace("{IV}", &STANDARD.encode(iv))
        .replace("{BODY}", &STANDARD.encode(body)))
}

fn key(password: &str, salt: &[u8]) -> LessSafeKey {
    let mut bytes = [0u8; 32];
    let rounds = std::num::NonZeroU32::new(ROUNDS).expect("not zero");
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, rounds, salt, password.as_bytes(), &mut bytes);
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &bytes).expect("the key has the right length"))
}

/// What is shown until the right password is typed. It gives nothing away, not
/// even the name of the trip.
const PAGE: &str = r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex">
<title>Protected travel plan</title>
<style>
:root { color-scheme:light dark; }
body { margin:0; min-height:100vh; display:grid; place-items:center; font:16px "Segoe UI",system-ui,sans-serif; }
form { width:min(320px,90vw); display:grid; gap:12px; text-align:center; }
input,button { font:inherit; padding:10px 14px; border-radius:8px; border:1px solid #8886; }
button { background:#b7372b; color:#fff; border:0; cursor:pointer; }
</style></head>
<body><form id="lock">
<h2>Protected travel plan</h2>
<input id="password" type="password" placeholder="Password" autocomplete="current-password" autofocus required>
<button id="open">Open</button>
<div id="message" role="alert"></div>
</form>
<script>
const bytes = text => Uint8Array.from(atob(text), c => c.charCodeAt(0));
const salt = bytes("{SALT}"), iv = bytes("{IV}");
const body = "{BODY}";
document.getElementById("lock").addEventListener("submit", async event => {
  event.preventDefault();
  const message = document.getElementById("message");
  if (!window.crypto || !crypto.subtle) {
    message.textContent = "This viewer cannot unlock the page. Open it in a web browser.";
    return;
  }
  message.textContent = "Opening…";
  try {
    const secret = new TextEncoder().encode(document.getElementById("password").value);
    const base = await crypto.subtle.importKey("raw", secret, "PBKDF2", false, ["deriveKey"]);
    const key = await crypto.subtle.deriveKey(
      { name: "PBKDF2", salt, iterations: {ROUNDS}, hash: "SHA-256" },
      base, { name: "AES-GCM", length: 256 }, false, ["decrypt"]);
    const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv }, key, bytes(body));
    const page = new TextDecoder().decode(plain);
    document.open();
    document.write(page);
    document.close();
  } catch (error) {
    message.textContent = "Wrong password.";
  }
});
</script></body></html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// What the script in the page does.
    fn unlock(page: &str, password: &str) -> Option<String> {
        let part = |start: &str| {
            let rest = &page[page.find(start).unwrap() + start.len()..];
            STANDARD.decode(&rest[..rest.find('"').unwrap()]).unwrap()
        };
        let mut body = part("const body = \"");
        let iv: [u8; 12] = part(", iv = bytes(\"").try_into().unwrap();
        let plain = key(password, &part("const salt = bytes(\""))
            .open_in_place(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut body)
            .ok()?;
        Some(String::from_utf8(plain.to_vec()).unwrap())
    }

    #[test]
    fn only_the_password_opens_the_page() {
        let html = "<h1>SECRET 京都</h1>".to_string();
        assert_eq!(protect(html.clone(), "").unwrap(), html);
        let locked = protect(html.clone(), "sakura 2027").unwrap();
        assert!(!locked.contains("SECRET"));
        assert_eq!(unlock(&locked, "sakura 2027"), Some(html));
        assert_eq!(unlock(&locked, "sakura 2028"), None);
    }
}
