//! Coordinates of well-known places, so that most stops appear on the map
//! without looking anything up online.

/// name (lower case, plain letters), latitude, longitude
const PLACES: &[(&str, f64, f64)] = &[
    // Hokkaido and Tohoku
    ("sapporo", 43.0621, 141.3544), ("otaru", 43.1907, 140.9947), ("hakodate", 41.7687, 140.7288),
    ("asahikawa", 43.7706, 142.3650), ("furano", 43.3420, 142.3832), ("noboribetsu", 42.4128, 141.1063),
    ("cts", 42.7752, 141.6923), ("aomori", 40.8246, 140.7406), ("morioka", 39.7036, 141.1527),
    ("sendai", 38.2682, 140.8694), ("matsushima", 38.3802, 141.0673), ("akita", 39.7199, 140.1024),
    ("yamagata", 38.2554, 140.3396), ("ginzan onsen", 38.5700, 140.5305), ("fukushima", 37.7608, 140.4748),
    // Kanto
    ("tokyo", 35.6812, 139.7671), ("shinjuku", 35.6896, 139.7006), ("shibuya", 35.6580, 139.7016),
    ("asakusa", 35.7148, 139.7967), ("ueno", 35.7138, 139.7770), ("akihabara", 35.6984, 139.7731),
    ("ginza", 35.6717, 139.7650), ("harajuku", 35.6702, 139.7027), ("odaiba", 35.6300, 139.7800),
    ("haneda", 35.5494, 139.7798), ("hnd", 35.5494, 139.7798), ("narita", 35.7720, 140.3929),
    ("nrt", 35.7720, 140.3929), ("yokohama", 35.4437, 139.6380), ("kamakura", 35.3192, 139.5467),
    ("enoshima", 35.2997, 139.4800), ("hakone", 35.2324, 139.1069), ("odawara", 35.2562, 139.1553),
    ("nikko", 36.7199, 139.6982), ("kawagoe", 35.9251, 139.4858), ("maihama", 35.6366, 139.8831),
    ("disneyland", 35.6329, 139.8804), ("karuizawa", 36.3486, 138.5970), ("kusatsu", 36.6227, 138.5960),
    // Chubu
    ("kawaguchiko", 35.4983, 138.7688), ("mount fuji", 35.3606, 138.7274), ("fuji", 35.3606, 138.7274),
    ("atami", 35.0960, 139.0717), ("shizuoka", 34.9756, 138.3828), ("nagoya", 35.1709, 136.8815),
    ("ngo", 34.8584, 136.8054), ("nagano", 36.6486, 138.1948), ("matsumoto", 36.2380, 137.9720),
    ("takayama", 36.1461, 137.2522), ("shirakawa-go", 36.2578, 136.9060), ("shirakawago", 36.2578, 136.9060),
    ("kanazawa", 36.5613, 136.6562), ("toyama", 36.6953, 137.2113), ("niigata", 37.9161, 139.0364),
    ("magome", 35.5270, 137.5670), ("tsumago", 35.5773, 137.5960),
    // Kansai
    ("kyoto", 35.0116, 135.7681), ("arashiyama", 35.0094, 135.6668), ("uji", 34.8844, 135.7998),
    ("osaka", 34.7025, 135.4959), ("namba", 34.6660, 135.5010), ("kix", 34.4320, 135.2304),
    ("itm", 34.7855, 135.4380), ("nara", 34.6851, 135.8048), ("kobe", 34.6901, 135.1955),
    ("himeji", 34.8394, 134.6939), ("koyasan", 34.2130, 135.5830), ("mount koya", 34.2130, 135.5830),
    ("kinosaki", 35.6262, 134.8130), ("ise", 34.4873, 136.7093), ("amanohashidate", 35.5700, 135.1920),
    // Chugoku, Shikoku
    ("hiroshima", 34.3963, 132.4594), ("miyajima", 34.2960, 132.3196), ("itsukushima", 34.2960, 132.3196),
    ("okayama", 34.6663, 133.9180), ("kurashiki", 34.5960, 133.7724), ("naoshima", 34.4600, 133.9955),
    ("onomichi", 34.4050, 133.1930), ("matsue", 35.4640, 133.0636), ("izumo", 35.3670, 132.7550),
    ("tottori", 35.4940, 134.2250), ("takamatsu", 34.3505, 134.0470), ("matsuyama", 33.8392, 132.7657),
    ("tokushima", 34.0740, 134.5510), ("kochi", 33.5670, 133.5430),
    // Kyushu and Okinawa
    ("fukuoka", 33.5902, 130.4207), ("hakata", 33.5897, 130.4207), ("fuk", 33.5859, 130.4507),
    ("nagasaki", 32.7503, 129.8777), ("kumamoto", 32.7898, 130.6880), ("beppu", 33.2795, 131.5000),
    ("yufuin", 33.2630, 131.3550), ("kagoshima", 31.5836, 130.5418), ("miyazaki", 31.9155, 131.4320),
    ("yakushima", 30.3600, 130.5300), ("naha", 26.2124, 127.6809), ("oka", 26.2064, 127.6465),
    ("okinawa", 26.2124, 127.6809), ("ishigaki", 24.3406, 124.1555),
    // Japanese spellings of the big ones
    ("東京", 35.6812, 139.7671), ("京都", 35.0116, 135.7681), ("大阪", 34.7025, 135.4959),
    ("奈良", 34.6851, 135.8048), ("広島", 34.3963, 132.4594), ("札幌", 43.0621, 141.3544),
    ("福岡", 33.5902, 130.4207), ("金沢", 36.5613, 136.6562), ("名古屋", 35.1709, 136.8815),
];

/// The form under which names are compared: "Tōkyō Station" → "tokyo".
pub fn key(name: &str) -> String {
    let mut k: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ō' | 'ô' => 'o',
            'ū' | 'û' => 'u',
            c => c,
        })
        .collect();
    for suffix in [" station", " airport", " city", " eki"] {
        if let Some(rest) = k.strip_suffix(suffix) {
            k = rest.to_string();
        }
    }
    k
}

/// (latitude, longitude) of a known place.
pub fn find(name: &str) -> Option<(f64, f64)> {
    let k = key(name);
    PLACES.iter().find(|p| p.0 == k).map(|p| (p.1, p.2))
}

/// Great-circle distance in kilometres.
pub fn distance_km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (lat1, lat2) = (a.0.to_radians(), b.0.to_radians());
    let dlat = lat2 - lat1;
    let dlon = (b.1 - a.1).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.sqrt().asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_are_recognised() {
        for name in ["Tokyo", " Tōkyō Station ", "東京"] {
            assert_eq!(find(name), Some((35.6812, 139.7671)), "{name}");
        }
        assert_eq!(find("My cousin's flat"), None);
    }

    #[test]
    fn tokyo_to_kyoto_is_about_370_km() {
        let d = distance_km(find("tokyo").unwrap(), find("kyoto").unwrap());
        assert!((360.0..380.0).contains(&d), "{d}");
    }
}
