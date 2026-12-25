//! Talks to desktop OneNote through its COM API, using Windows PowerShell as
//! the COM host. It only ever creates new pages; existing pages are untouched.
// Only the Windows app calls this.
#![cfg_attr(target_os = "android", allow(dead_code))]

use std::process::Command;

#[derive(Clone, Debug)]
pub struct Section {
    pub id: String,
    /// "Notebook / Section group / Section"
    pub path: String,
}

// The scripts must not contain double quotes: they are passed on the command line.
const PRELUDE: &str = r#"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
try {
    $on = New-Object -ComObject OneNote.Application
"#;

const EPILOGUE: &str = r#"
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
"#;

const LIST_SECTIONS: &str = r#"
    $xml = ''
    $on.GetHierarchy('', 3, [ref]$xml, 2)
    $doc = [xml]$xml
    foreach ($s in $doc.SelectNodes('//*[local-name()=''Section'']')) {
        if ($s.isInRecycleBin -eq 'true' -or $s.locked -eq 'true' -or $s.readOnly -eq 'true') { continue }
        $names = @()
        $node = $s
        while ($node -and $node.LocalName -ne 'Notebooks') {
            $names = @($node.name) + $names
            $node = $node.ParentNode
        }
        [Console]::WriteLine($s.ID + [char]9 + ($names -join ' / '))
    }
"#;

const CREATE_PAGE: &str = r#"
    $xml = [IO.File]::ReadAllText($env:JP_PAGE_XML, [Text.Encoding]::UTF8)
    $pageId = ''
    $on.CreateNewPage($env:JP_SECTION_ID, [ref]$pageId, 0)
    try {
        $xml = ([regex]'\{PAGE_ID\}').Replace($xml, $pageId, 1)
        $on.UpdatePageContent($xml)
    } catch {
        # Do not leave an empty page behind.
        $on.DeleteHierarchy($pageId)
        throw
    }
    try { $on.NavigateTo($pageId) } catch {}
    [Console]::WriteLine($pageId)
"#;

fn run(body: &str, env: &[(&str, &str)]) -> Result<String, String> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("{PRELUDE}{body}{EPILOGUE}"))
        .envs(env.iter().copied());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Could not start PowerShell: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("OneNote reported an error: {}", err.trim()))
    }
}

pub fn list_sections() -> Result<Vec<Section>, String> {
    let out = run(LIST_SECTIONS, &[])?;
    Ok(out
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(id, path)| Section {
            id: id.to_string(),
            path: path.to_string(),
        })
        .collect())
}

/// Creates a new page in `section_id` and returns its id.
pub fn create_page(section_id: &str, page_xml: &str) -> Result<String, String> {
    let file = std::env::temp_dir().join(format!("trip-planner-{}.xml", std::process::id()));
    std::fs::write(&file, page_xml).map_err(|e| format!("Could not write temp file: {e}"))?;
    let result = run(
        CREATE_PAGE,
        &[
            ("JP_PAGE_XML", &file.to_string_lossy()),
            ("JP_SECTION_ID", section_id),
        ],
    );
    let _ = std::fs::remove_file(&file);
    result.map(|s| s.trim().to_string())
}
