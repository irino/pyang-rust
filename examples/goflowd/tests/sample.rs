// SPDX-License-Identifier: BSD-2-Clause
use goflowd_config_example::generated::{Direction, Ipfix, PATTERNS};
use goflowd_config_example::resolve::{pipelines, ResolveError};
use goflowd_config_example::{load, LoadError};
use pyang_rust_runtime::{compile_pattern, Validate, ValidationError};

const SAMPLE: &str = include_str!("../config.json");

/// The sample with one top-level key replaced by `value`.
fn sample_with(key: &str, value: &str) -> String {
    let mut doc: serde_json::Value = serde_json::from_str(SAMPLE).unwrap();
    doc[key] = serde_json::from_str(value).unwrap();
    doc.to_string()
}

fn violations(text: &str) -> Vec<ValidationError> {
    match load(text) {
        Err(LoadError::Invalid(errors)) => errors,
        other => panic!("expected constraint violations, got {other:?}"),
    }
}

fn has(errors: &[ValidationError], path: &str, text: &str) -> bool {
    errors
        .iter()
        .any(|e| e.path == path && e.message.contains(text))
}

#[test]
fn parses_the_goflowd_readme_sample() {
    let cfg: Ipfix = serde_json::from_str(SAMPLE).expect("sample must parse");

    let op = &cfg.observation_point[0];
    assert_eq!(op.name.as_deref(), Some("pcap"));
    assert_eq!(op.observation_domain_id, Some(1));
    assert_eq!(op.if_name, vec!["enp0s3".to_string()]);
    assert_eq!(op.direction, Some(Direction::Ingress));
    assert_eq!(op.selection_process, vec!["All".to_string()]);

    let selector = &cfg.selection_process[0].selector[0];
    assert!(selector.select_all.is_some());

    let cache = &cfg.cache[0];
    let timeout = cache.timeout_cache.as_ref().expect("timeoutCache");
    assert_eq!(timeout.max_flows, Some(4096));
    let field = &timeout
        .cache_layout
        .as_ref()
        .expect("cacheLayout")
        .cache_field[0];
    assert_eq!(field.ie_name.as_deref(), Some("sourceIPv4Address"));
    assert!(field.is_flow_key.is_some());
}

#[test]
fn the_sample_satisfies_the_model() {
    let cfg: Ipfix = serde_json::from_str(SAMPLE).unwrap();
    assert_eq!(cfg.validate(), Ok(()));
}

#[test]
fn resolves_the_name_references_of_the_sample() {
    let cfg = load(SAMPLE).unwrap();
    let pipelines = pipelines(&cfg).unwrap();
    assert_eq!(pipelines.len(), 1);
    let selection = &pipelines[0].selections[0];
    assert_eq!(selection.selection_process.name.as_deref(), Some("All"));
    assert_eq!(selection.cache.name.as_deref(), Some("Flow cache"));
    assert_eq!(selection.exporting_processes.len(), 1);
    assert_eq!(
        selection.exporting_processes[0].name.as_deref(),
        Some("UDP")
    );
}

#[test]
fn accepts_plain_and_module_qualified_augment_names() {
    let plain =
        r#"{"observationPoint":[{"name":"p","observationDomainId":1,"offlineFile":"a.pcap"}]}"#;
    let qualified = r#"{"observationPoint":[{"name":"p","observationDomainId":1,"goflowd:offlineFile":"a.pcap"}]}"#;
    for text in [plain, qualified] {
        let cfg: Ipfix = serde_json::from_str(text).unwrap();
        assert_eq!(
            cfg.observation_point[0].offline_file.as_deref(),
            Some("a.pcap")
        );
    }
}

#[test]
fn serializes_the_sample_so_that_it_reads_back_the_same() {
    let cfg: Ipfix = serde_json::from_str(SAMPLE).unwrap();
    let text = serde_json::to_string(&cfg).unwrap();
    let again: Ipfix = serde_json::from_str(&text).unwrap();
    assert_eq!(cfg, again);
    // Nothing is written for absent nodes.
    assert!(!text.contains("null,") && !text.contains(":null"));
}

#[test]
fn serializes_as_rfc_7951_json() {
    let text = r#"{"observationPoint":[{"name":"p","observationDomainId":1,"offlineFile":"a.pcap","goflowd:maxObservingPackets":7}],
        "selectionProcess":[{"name":"s","selector":[{"name":"x","selectAll":[null]}]}]}"#;
    let cfg: Ipfix = serde_json::from_str(text).unwrap();
    let json: serde_json::Value = serde_json::to_value(&cfg).unwrap();
    let op = &json["observationPoint"][0];
    // Nodes of another module are module-qualified.
    assert_eq!(op["goflowd:offlineFile"], "a.pcap");
    assert!(op.get("offlineFile").is_none());
    // uint64 is a string.
    assert_eq!(op["goflowd:maxObservingPackets"], "7");
    // empty is [null].
    assert_eq!(
        json["selectionProcess"][0]["selector"][0]["selectAll"],
        serde_json::json!([null])
    );
}

#[test]
fn rejects_unknown_fields() {
    let text = r#"{"observationPoint":[{"name":"p","bogus":1}]}"#;
    assert!(serde_json::from_str::<Ipfix>(text).is_err());
}

#[test]
fn empty_leaf_requires_null_array() {
    let text = r#"{"selectionProcess":[{"name":"s","selector":[{"name":"x","selectAll":true}]}]}"#;
    assert!(serde_json::from_str::<Ipfix>(text).is_err());
}

#[test]
fn accepts_64_bit_integers_as_numbers_or_strings() {
    for value in ["18446744073709551615", "\"18446744073709551615\""] {
        let text = format!(
            r#"{{"observationPoint":[{{"name":"p","goflowd:maxObservingPackets":{value}}}]}}"#
        );
        let cfg: Ipfix = serde_json::from_str(&text).unwrap();
        assert_eq!(
            cfg.observation_point[0].max_observing_packets,
            Some(u64::MAX)
        );
    }
}

#[test]
fn reports_dangling_references() {
    let text = sample_with(
        "observationPoint",
        r#"[{"name":"pcap","observationDomainId":1,"ifName":["e"],"selectionProcess":["nope"]}]"#,
    );
    let errors = violations(&text);
    assert!(has(
        &errors,
        r#"/observationPoint[name="pcap"]/selectionProcess[0]"#,
        "non-existent"
    ));
    // resolve reports the same problem for a caller that skips validation
    let cfg: Ipfix = serde_json::from_str(&text).unwrap();
    assert!(matches!(
        pipelines(&cfg),
        Err(ResolveError::Unknown { ref name, .. }) if name == "nope"
    ));
}

#[test]
fn reports_duplicate_keys() {
    let text = sample_with(
        "selectionProcess",
        r#"[{"name":"All","cache":"Flow cache","selector":[{"name":"s","selectAll":[null]}]},
            {"name":"All","cache":"Flow cache","selector":[{"name":"s","selectAll":[null]}]}]"#,
    );
    let errors = violations(&text);
    assert!(has(
        &errors,
        r#"/selectionProcess[name="All"]"#,
        "duplicate"
    ));
}

#[test]
fn reports_a_missing_mandatory_leaf() {
    let text = sample_with(
        "observationPoint",
        r#"[{"name":"pcap","ifName":["e"],"selectionProcess":["All"]}]"#,
    );
    let errors = violations(&text);
    assert!(has(
        &errors,
        r#"/observationPoint[name="pcap"]/observationDomainId"#,
        "missing mandatory"
    ));
}

#[test]
fn reports_two_cases_of_one_choice() {
    let text = sample_with(
        "selectionProcess",
        r#"[{"name":"All","cache":"Flow cache","selector":[
              {"name":"s","selectAll":[null],"sampCountBased":{"packetInterval":1,"packetSpace":1}}]}]"#,
    );
    let errors = violations(&text);
    assert!(has(
        &errors,
        r#"/selectionProcess[name="All"]/selector[name="s"]"#,
        "only one case"
    ));
}

#[test]
fn reports_an_integer_out_of_range() {
    let text = sample_with(
        "cache",
        r#"[{"name":"Flow cache","exportingProcess":["UDP"],"timeoutCache":{"maxFlows":10,
              "cacheLayout":{"cacheField":[{"name":"f","ieId":0}]}}}]"#,
    );
    let errors = violations(&text);
    assert!(has(
        &errors,
        r#"/cache[name="Flow cache"]/timeoutCache/cacheLayout/cacheField[name="f"]/ieId"#,
        "out of range"
    ));
}

#[test]
fn checks_decimal64_given_as_a_string() {
    let text = sample_with(
        "selectionProcess",
        r#"[{"name":"All","cache":"Flow cache","selector":[
              {"name":"s","sampUniProb":{"probability":"1.5"}}]}]"#,
    );
    let errors = violations(&text);
    assert!(has(
        &errors,
        r#"/selectionProcess[name="All"]/selector[name="s"]/sampUniProb/probability"#,
        "out of range"
    ));
}

fn exporting_process_with_mode(mode: &str) -> String {
    sample_with(
        "exportingProcess",
        &format!(
            r#"[{{"name":"UDP","exportMode":"{mode}","destination":[{{"name":"d","fileWriter":{{"file":"f"}}}}]}}]"#
        ),
    )
}

#[test]
fn accepts_plain_and_qualified_identityref_values() {
    for mode in ["parallel", "ietf-ipfix-psamp:parallel"] {
        load(&exporting_process_with_mode(mode)).unwrap_or_else(|e| panic!("{mode}: {e:?}"));
    }
}

#[test]
fn reports_an_identityref_that_is_not_derived_from_the_base() {
    // Not an identity at all, an identity of another base, and one that is
    // the base itself (an identityref value is derived from the base).
    for mode in ["bogus", "BOB", "exportMode", "ietf-ipfix-psamp:BOB"] {
        let errors = violations(&exporting_process_with_mode(mode));
        assert!(
            has(
                &errors,
                "/exportingProcess[name=\"UDP\"]/exportMode",
                "not an identity derived"
            ),
            "{mode}: {errors:?}"
        );
    }
}

#[test]
fn reports_an_empty_name() {
    let text = sample_with("cache", r#"[{"name":"","immediateCache":{}}]"#);
    let errors = violations(&text);
    assert!(errors
        .iter()
        .any(|e| e.path.starts_with("/cache[") && e.message.contains("length 0")));
}

#[test]
fn every_generated_pattern_is_supported() {
    assert!(!PATTERNS.is_empty());
    for pattern in PATTERNS {
        compile_pattern(pattern).unwrap_or_else(|e| panic!("{pattern}: {e}"));
    }
}
