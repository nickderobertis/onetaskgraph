//! The one grammar a document's title template is held to, and the title it makes and reads back.

use std::collections::BTreeMap;

use onetaskgraph_plugin_api::TitleTemplate;
use serde_json::{Value, json};

#[test]
fn text_on_either_side_both_or_neither_is_read_and_titles_a_document() {
    for (text, issue) in [
        ("{{ title }}", "Cost"),
        ("{{title}}", "Cost"),
        ("SPIKE: {{ title }}", "SPIKE: Cost"),
        ("{{   title}} (spike)", "Cost (spike)"),
        ("[a] {{ title }} {b}", "[a] Cost {b}"),
    ] {
        let template = TitleTemplate::parse(text).unwrap();
        assert_eq!(template.as_str(), text);
        assert_eq!(template.issue_title("Cost"), issue);
        assert_eq!(template.title_within(issue), Some("Cost"));
        assert_eq!(template.reported(issue), "Cost");
        assert_eq!(template.adds_nothing(), issue == "Cost", "{text}");
    }
}

#[test]
fn an_edited_title_is_reported_whole_and_the_match_is_exact() {
    let template = TitleTemplate::parse("SPIKE: {{ title }}").unwrap();
    for edited in ["spike: Cost", "DESIGN: Cost", "Cost", "SPIKE: "] {
        assert_eq!(template.title_within(edited), None, "{edited}");
        assert_eq!(template.reported(edited), edited);
    }
    // The text before and after may not share characters: nothing is between them here.
    let both = TitleTemplate::parse("ab{{ title }}ba").unwrap();
    assert_eq!(both.title_within("aba"), None);
}

#[test]
fn a_title_holding_braces_is_put_in_as_it_is() {
    let template = TitleTemplate::parse("SPIKE: {{ title }}").unwrap();
    let issue = template.issue_title("Why {{ title }} {% x %}");
    assert_eq!(issue, "SPIKE: Why {{ title }} {% x %}");
    assert_eq!(template.reported(&issue), "Why {{ title }} {% x %}");
}

#[test]
fn every_refused_form_names_the_rule_it_broke() {
    for (value, rule) in [
        (json!("SPIKE"), "leaves out `{{ title }}`"),
        (json!(""), "leaves out `{{ title }}`"),
        (json!("{{ title }}{{title}}"), "more than once"),
        (json!("{{ name }}: {{ title }}"), "holds `{{` other than"),
        (json!("{{ title | upper }}"), "holds `{{` other than"),
        (json!("{{{ title }}}"), "holds `{{` other than"),
        (json!("{{ title }}}"), "holds `{{` other than"),
        (json!("a }} {{ title }}"), "holds `}}` other than"),
        (json!("{% if x %}{{ title }}"), "holds `{%` other than"),
        (json!("{{ title }} %}"), "holds `%}` other than"),
        (json!("{# x {{ title }}"), "holds `{#` other than"),
        (json!("{{ title }} #}"), "holds `#}` other than"),
        (json!("SPIKE:\n{{ title }}"), "line break"),
        (json!("SPIKE:\t{{ title }}"), "control character"),
        (json!("{{ title }}\u{2028}x"), "line break"),
        (json!(" {{ title }}"), "white space"),
        (json!("{{ title }} "), "white space"),
        (json!(7), "is not a string"),
        (json!(["{{ title }}"]), "is not a string"),
        (Value::Null, "is not a string"),
    ] {
        let metadata = BTreeMap::from([(TitleTemplate::METADATA_KEY.to_owned(), value.clone())]);
        let refused = TitleTemplate::from_metadata(&metadata).unwrap_err();
        assert!(
            refused.starts_with("onetaskgraph.title_template ") && refused.contains(rule),
            "{value}: {refused}"
        );
    }
}

#[test]
fn a_write_takes_the_template_it_states_then_the_one_held_then_the_plain_one() {
    let holding = |text: &str| {
        let mut metadata = BTreeMap::new();
        TitleTemplate::parse(text).unwrap().record(&mut metadata);
        metadata
    };
    let none = BTreeMap::new();
    let (stated, held) = (holding("A {{ title }}"), holding("B {{ title }}"));
    let of = |metadata, held| TitleTemplate::of_write(metadata, held).unwrap().to_string();
    assert_eq!(of(&stated, Some(&held)), "A {{ title }}");
    assert_eq!(of(&none, Some(&held)), "B {{ title }}");
    assert_eq!(of(&none, Some(&none)), "{{ title }}");
    assert_eq!(of(&none, None), "{{ title }}");
}

#[test]
fn it_crosses_json_as_the_string_it_was_written_as() {
    let template: TitleTemplate = serde_json::from_value(json!("SPIKE: {{title}}")).unwrap();
    assert_eq!(
        serde_json::to_value(&template).unwrap(),
        json!("SPIKE: {{title}}")
    );
    assert!(serde_json::from_value::<TitleTemplate>(json!("SPIKE")).is_err());
}
