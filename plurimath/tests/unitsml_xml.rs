#![cfg(feature = "facade")]
use serde_json::{json, Value};

fn parse(input: &str) -> Value {
    plurimath::request(&json!({
        "op": "parse",
        "format": "asciimath",
        "input": format!("\"unitsml({input})\""),
        "options": {},
    }))
}
fn write(model: &Value, options: Value) -> Value {
    plurimath::request(&json!({
        "op": "write",
        "format": "mathml",
        "model": model,
        "options": options,
    }))
}

#[test]
fn unitsml_xml_writer_matches_source_or_stays_unported() {
    let source: Value =
        serde_json::from_str(include_str!("../fixtures/unitsml-xml/rows.json")).unwrap();
    let mut equal = vec![];
    // Source rows with xml that stay unported here, listed if the floor fails.
    let mut skipped = vec![];
    // unitsdb-rs 0.1.3 reads UnitsDB v2.2.13 (dataset sha 9007abb8...), the
    // same dataset asciiunits 0.1.5 already carries; the direct unitsdb-rs
    // dependency previously pinned the pre-v2.2.13 dataset (sha 595e9871...)
    // the source rows were exported against. These forty-five rows now render
    // v2.2.13's corrected records and are not compared against the older
    // source XML: the year symbols (`a_year`, `a_tropical_year`,
    // `a_sidereal_year`), Coulomb and its k/u/m/M prefixed variants (derived
    // bases kilogram x ampere corrected to ampere x second), the ohm, gray
    // and lux families (dimensions corrected), `kip` (mass corrected to
    // force) and `in^3` (cubic inch gains a second quantity reference, so
    // the single-reference Quantity element drops as it does for every other
    // multi-reference unit). 708 -> 663 equal rows.
    const DATASET_CORRECTED: [&str; 45] = [
        "a_year",
        "C",
        "C*m^-2",
        "C*m^-3",
        "C*kg^-1",
        "in^3",
        "Ohm",
        "kip",
        "Gy",
        "Gy*s^-1",
        "lx",
        "a_tropical_year",
        "a_sidereal_year",
        "kC",
        "kC*m^-2",
        "kC*m^-3",
        "kC*kg^-1",
        "kOhm",
        "kGy",
        "kGy*s^-1",
        "klx",
        "uC",
        "uC*m^-2",
        "uC*m^-3",
        "uC*kg^-1",
        "uOhm",
        "uGy",
        "uGy*s^-1",
        "ulx",
        "mC",
        "mC*m^-2",
        "mC*m^-3",
        "mC*kg^-1",
        "mOhm",
        "mGy",
        "mGy*s^-1",
        "mlx",
        "MC",
        "MC*m^-2",
        "MC*m^-3",
        "MC*kg^-1",
        "MOhm",
        "MGy",
        "MGy*s^-1",
        "Mlx",
    ];
    for row in source["rows"].as_array().unwrap() {
        let input = row["input"].as_str().unwrap();
        if DATASET_CORRECTED.contains(&input) {
            continue;
        }
        let parsed = parse(input);
        if parsed["ok"] != true {
            if row["xml"].is_string() {
                skipped.push(format!("{input}: parse {}", parsed["error"]));
            }
            continue;
        }
        let actual = write(&parsed["model"], json!({"unitsml": {"xml": true}}));
        if actual["ok"] != true {
            assert_eq!(
                actual["error"]["code"], "unported_capability",
                "{input}: {actual}"
            );
            if row["xml"].is_string() {
                skipped.push(format!("{input}: {}", actual["error"]["message"]));
            }
            continue;
        }
        assert_eq!(
            actual["output"].as_str(),
            row["xml"].as_str(),
            "{input}: native output must match the source or stay unported"
        );
        equal.push(input);
    }
    for input in [
        "m", "kg", "uF", "uH", "sr", "ksr", "rad", "Mrad", "m^2", "N*m", "m*s^-1", "km*s^-1",
        "J*kg^-1",
    ] {
        assert!(equal.contains(&input), "{input} must be ported");
    }
    // A `/` inverts the power of every unit after it, as `a*b^-1` would.
    for input in ["km/h", "km/L", "kgf*s^2/m", "h-bar/E_h"] {
        assert!(equal.contains(&input), "{input} must be ported");
    }
    // asciiunits 0.1.5 (unitsdb v2.2.13; unitsdb da999eb, "Correct the
    // kelvin, time and year symbols") removed the angle-minute spellings
    // `'_min` and `prime_min` from the time minute, so the two source rows
    // that use them (source-unitsml-xml/1, unitsdb sha 595e...) now refuse
    // to parse instead of matching; the v2.2.13 dataset corrections noted
    // above take 708 down to 663 equal rows.
    assert!(
        equal.len() >= 663,
        "{} equal source rows; unported rows with source xml:\n{}",
        equal.len(),
        skipped.join("\n")
    );
}

#[test]
fn unitsml_without_xml_keeps_the_plain_row() {
    let parsed = parse("uF");
    let plain = write(&parsed["model"], json!({}));
    assert_eq!(plain["ok"], true, "{plain}");
    for options in [json!({"unitsml": {}}), json!({"unitsml": {"xml": false}})] {
        assert_eq!(write(&parsed["model"], options), plain);
    }
    let unknown = write(&parsed["model"], json!({"unitsml": {"other": true}}));
    assert_eq!(unknown["error"]["code"], "unported_capability", "{unknown}");
}
