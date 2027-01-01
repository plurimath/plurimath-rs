use super::{parse, source_document_rows};
use moxml::document::{ContentRow, ElementRow};
use serde_json::{json, Map, Value};

#[test]
fn source_xml_models_match_common_ir() {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../fixtures/xml-parse/source-models.json")).unwrap();
    for case in fixtures["cases"].as_array().unwrap() {
        let actual = parse(
            case["input"].as_str().unwrap(),
            case["input_format"].as_str().unwrap(),
            &json!({}),
        );
        assert_eq!(actual, Ok(case["model"].clone()), "{}", case["id"]);
    }
}

#[test]
fn xml_errors_and_unimplemented_nodes_are_explicit() {
    let malformed = parse("<math><mi>x</math>", "mathml", &json!({})).unwrap_err();
    assert_eq!(malformed["code"], "PARSE_ERROR");
    assert_eq!(malformed["byte_offset"], 0);
    let incomplete = parse(
        "<math><apply><ci>x</ci></apply></math>",
        "mathml",
        &json!({}),
    )
    .unwrap_err();
    assert_eq!(incomplete["code"], "INCOMPLETE_XML_TRANSLATION");
}

#[test]
fn maction_selects_its_shown_child_like_the_ruby_oracle() {
    let shown = |source: &str| {
        let model = parse(source, "mathml", &json!({})).unwrap();
        match &model["fields"]["value"] {
            Value::Array(values) if values.len() == 1 => values[0].clone(),
            other => panic!("{source}: {other}"),
        }
    };
    let symbol = |name: &str| json!({"class": "Math::Symbols::Symbol", "fields": {"value": name}});
    // selection defaults to 1; a non-digit, zero or out-of-range value falls
    // back to the first child; whitespace around the digits is stripped.
    assert_eq!(
        shown("<math><maction><mi>x</mi><mi>y</mi></maction></math>"),
        symbol("x")
    );
    assert_eq!(
        shown("<math><maction selection=\"2\"><mi>x</mi><mi>y</mi></maction></math>"),
        symbol("y")
    );
    assert_eq!(
        shown("<math><maction selection=\"0\"><mi>x</mi><mi>y</mi></maction></math>"),
        symbol("x")
    );
    assert_eq!(
        shown("<math><maction selection=\"99\"><mi>x</mi><mi>y</mi></maction></math>"),
        symbol("x")
    );
    assert_eq!(
        shown("<math><maction selection=\"abc\"><mi>x</mi><mi>y</mi></maction></math>"),
        symbol("x")
    );
    assert_eq!(
        shown("<math><maction selection=\" 2 \"><mi>x</mi><mi>y</mi></maction></math>"),
        symbol("y")
    );
    // malignmark and maligngroup are not children; text children count.
    assert_eq!(
        shown("<math><maction selection=\"2\"><mi>x</mi><malignmark/><mi>y</mi></maction></math>"),
        symbol("y")
    );
    assert_eq!(
        shown("<math><maction selection=\"2\"><mi>x</mi>tail<mi>y</mi></maction></math>"),
        symbol("tail")
    );
    // No children yields nil: the formula is empty.
    let empty = parse("<math><maction></maction></math>", "mathml", &json!({})).unwrap();
    assert_eq!(empty["fields"]["value"], json!([]));
}

#[test]
fn semantics_annotation_xml_reads_its_content_as_text() {
    let symbol =
        |value: &str| json!({"class": "Math::Symbols::Symbol", "fields": {"value": value}});
    let model = parse(
        "<math><semantics><mi>x</mi>\
         <annotation-xml encoding=\"MathML-Content\">\n  <mrow>\n    <mi>a</mi>\n    \
         <mo>+</mo>\n    <mn>1</mn>\n  </mrow>\n</annotation-xml>\
         <annotation encoding=\"application/x-tex\">x</annotation></semantics></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["fields"]["parameter_two"],
        json!([
            {"annotation": [symbol("x")]},
            {"annotation-xml": [symbol("a+1")]}
        ])
    );
}

#[test]
fn unknown_elements_are_dropped_like_the_ruby_oracle() {
    // An element outside the mml model mapping is dropped with its subtree
    // and contributes nil — <foo>2</foo> leaves the exponent nil.
    let model = parse(
        "<math><msup><mn>5</mn><foo>2</foo></msup></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    let power = &model["fields"]["value"][0];
    assert_eq!(power["class"], "Math::Function::Power");
    assert_eq!(power["fields"]["parameter_one"]["fields"]["value"], "5");
    assert_eq!(power["fields"]["parameter_two"], Value::Null);

    // A dropped element takes no argument position.
    let model = parse(
        "<math><mfrac><foo><mn>9</mn></foo><mn>1</mn><mn>2</mn></mfrac></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    let frac = &model["fields"]["value"][0];
    assert_eq!(frac["class"], "Math::Function::Frac");
    assert_eq!(frac["fields"]["parameter_one"]["fields"]["value"], "1");
    assert_eq!(frac["fields"]["parameter_two"]["fields"]["value"], "2");

    // Elements the mml model does not know (`mtest`) are dropped too.
    let model = parse("<math><mtest></mtest></math>", "mathml", &json!({})).unwrap();
    assert_eq!(model["fields"]["value"], json!([]));
    let model = parse(
        "<math><msup><mn>5</mn><mtest/></msup></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["fields"]["parameter_two"],
        Value::Null
    );

    // Elements the mml model knows but the Translator has no method for
    // (content MathML) stay refused.
    for source in ["<math><apply/></math>", "<math><pi/></math>"] {
        let incomplete = parse(source, "mathml", &json!({})).unwrap_err();
        assert_eq!(incomplete["code"], "INCOMPLETE_XML_TRANSLATION", "{source}");
    }
}

#[test]
fn the_document_root_is_read_as_math_whatever_its_tag_or_namespace() {
    let symbol = |name: &str| json!({"class": "Math::Symbols::Symbol", "fields": {"value": name}});
    // A non-math root is the Math container: its mapped children are read,
    // and an unmapped child such as a nested <math> is dropped.
    let model = parse("<page><math><mi>x</mi></math></page>", "mathml", &json!({})).unwrap();
    assert_eq!(model["class"], "Math::Formula");
    assert_eq!(model["fields"]["value"], json!([]));
    let model = parse("<foo><mi>x</mi></foo>", "mathml", &json!({})).unwrap();
    assert_eq!(model["fields"]["value"], json!([symbol("x")]));

    // The root's namespace is not checked, and a foreign default namespace
    // still reads its unprefixed children by local name.
    let model = parse(
        "<math xmlns=\"http://www.w3.org/1999/xhtml\"><merror><mi>A</mi></merror></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["class"],
        "Math::Function::Merror"
    );
    let model = parse(
        "<math xmlns=\"http://www.w3.org/2010/Math/MathML\"><mi>x</mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(model["fields"]["value"], json!([symbol("x")]));
}

#[test]
fn child_mappings_and_prefixed_children_follow_the_mml_model() {
    // Prefixed elements match in the MathML namespace or the document's
    // namespace; any other namespace is skipped.
    let model = parse(
        "<math xmlns=\"http://example.com\"><q:mi xmlns:q=\"http://example.com\">x</q:mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(model["fields"]["value"][0]["fields"]["value"], "x");
    let model = parse(
        "<math><q:mi xmlns:q=\"urn:x\">x</q:mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(model["fields"]["value"], json!([]));

    // Each mml class maps only its own children: mtable holds rows, a row
    // holds cells, and a bare token inside mtable is dropped.
    let model = parse(
        "<math><mtable><mi>x</mi></mtable></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["class"],
        "Math::Function::Table"
    );
    assert_eq!(model["fields"]["value"][0]["fields"]["value"], json!([]));
    let model = parse(
        "<math><mtable><mtr><mtd><mi>x</mi></mtd></mtr></mtable></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["fields"]["value"][0]["class"],
        "Math::Function::Tr"
    );
}

#[test]
fn html_requires_its_source_markup_grammar() {
    let input = "<html><body><math><mi>x</mi></math></body></html>";
    let error = parse(input, "html", &json!({})).unwrap_err();
    assert_eq!(error["code"], "INCOMPLETE_HTML_GRAMMAR");
}

#[test]
fn namespace_and_empty_argument_positions_follow_source_reader() {
    let model = parse(
        "<math xmlns:q=\"urn:foreign\"><mi q:mathvariant=\"bold\">x</mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["class"],
        "Math::Symbols::Symbol"
    );
    let model = parse(
        "<math><mfrac><none/><mi>x</mi></mfrac></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["fields"]["parameter_one"],
        Value::Null
    );
    assert_eq!(
        model["fields"]["value"][0]["fields"]["parameter_two"]["fields"]["value"],
        "x"
    );
}

#[test]
fn mpadded_keeps_its_authored_spacing_attributes() {
    let model = parse(
        "<math><mpadded lspace=\"0.2em\" rspace=\"0.3em\" voffset=\"0.4ex\"><mi>y</mi></mpadded></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["fields"]["options"],
        json!({"lspace": "0.2em", "rspace": "0.3em", "voffset": "0.4ex"})
    );
}

#[test]
fn source_text_setter_decodes_its_literal_entity_once() {
    let model = parse(
        "<math><mtext>a&amp;amp;b</mtext></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        model["fields"]["value"][0]["fields"]["parameter_one"],
        "aunicode[:&]b"
    );
}

#[test]
fn frozen_source_xml_models_remain_exact() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../fixtures/xml-parse/recovery-frozen-models.json"
    ))
    .unwrap();
    assert_eq!(fixture["rows"].as_array().unwrap().len(), 477);
    for row in fixture["rows"].as_array().unwrap() {
        assert_eq!(
            parse(
                row["input"].as_str().unwrap(),
                row["format"].as_str().unwrap(),
                &json!({})
            )
            .unwrap(),
            row["model"],
            "source model {}",
            row["id"]
        );
    }
}

fn recovery_dom(rows: &[ElementRow], index: usize) -> Value {
    let row = &rows[index];
    let mut children = Vec::new();
    let mut text = String::new();
    for content in &row.content {
        let child = match content {
            ContentRow::Element(index) => {
                let child = recovery_dom(rows, *index);
                text.push_str(child["text"].as_str().unwrap());
                child
            }
            ContentRow::Text(value) => {
                text.push_str(value);
                json!({"kind":"text","text":value})
            }
            ContentRow::CData(value) => {
                text.push_str(value);
                json!({"kind":"cdata","text":value})
            }
            ContentRow::Comment(value) => json!({"kind":"comment","text":value}),
            ContentRow::ProcessingInstruction { target, data } => {
                json!({"kind":"pi","target":target,"text":data})
            }
        };
        children.push(child);
    }
    let name = |name: &moxml::document::QName| {
        name.prefix
            .as_ref()
            .map(|prefix| format!("{prefix}:{}", name.local))
            .unwrap_or_else(|| name.local.clone())
    };
    let attributes: Map<String, Value> = row
        .attributes
        .iter()
        .map(|attribute| (name(&attribute.name), json!(attribute.value)))
        .collect();
    json!({"kind":"element","name":name(&row.name),"text":text,"attributes":attributes,"children":children})
}

#[test]
fn source_lexical_values_refusals_and_retained_policy_gates() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../fixtures/xml-parse/recovery-lexical-cases.json"
    ))
    .unwrap();
    let mut limits = 0;
    for case in fixture["rows"].as_array().unwrap() {
        let actual = source_document_rows(case["xml"].as_str().unwrap());
        if let Some(limit) = case.get("native_policy_limit") {
            let error = actual.unwrap_err();
            assert!(
                error["message"]
                    .as_str()
                    .unwrap()
                    .contains(limit["message"].as_str().unwrap()),
                "policy {}: {error}",
                case["id"]
            );
            limits += 1;
        } else if case.get("error").is_some() {
            assert!(actual.is_err(), "source refusal {}", case["id"]);
        } else {
            assert_eq!(
                recovery_dom(&actual.unwrap(), 0),
                case["tree"],
                "source DOM {}",
                case["id"]
            );
        }
    }
    assert_eq!(fixture["rows"].as_array().unwrap().len(), 61);
    assert_eq!(limits, 18);
}

#[test]
fn current_ruby_facade_recovery_and_scalar_boundaries() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../fixtures/xml-parse/recovery-current-models.json"
    ))
    .unwrap();
    for case in fixture["rows"].as_array().unwrap() {
        let actual = parse(
            case["input"].as_str().unwrap(),
            case["format"].as_str().unwrap(),
            &json!({}),
        );
        if let Some(limit) = case.get("native_policy_limit") {
            assert!(actual.unwrap_err()["message"]
                .as_str()
                .unwrap()
                .contains(limit["message"].as_str().unwrap()));
        } else if case.get("error").is_some() {
            assert!(actual.is_err(), "source refusal {}", case["id"]);
        } else {
            assert_eq!(
                actual.unwrap(),
                case["model"],
                "current source {}",
                case["id"]
            );
        }
    }
    assert_eq!(fixture["rows"].as_array().unwrap().len(), 17);
}

#[test]
fn reader_keeps_ms_quotes_mstyle_background_and_mstack_geometry() {
    let parse_mathml = |source: &str| parse(source, "mathml", &json!({})).unwrap();
    let ms = parse_mathml("<math><ms lquote=\"'\" rquote=\"'\">x</ms></math>");
    assert_eq!(
        ms["fields"]["value"][0]["fields"]["options"],
        json!({"lquote": "'", "rquote": "'"})
    );
    let plain = parse_mathml("<math><ms>x</ms></math>");
    assert!(plain["fields"]["value"][0]["fields"]
        .get("options")
        .is_none());
    let background =
        parse_mathml("<math><mstyle mathbackground=\"red\"><mi>x</mi></mstyle></math>");
    let color = &background["fields"]["value"][0];
    assert_eq!(color["class"], "Math::Function::Color");
    assert_eq!(color["fields"]["options"], json!({"backgroundcolor": true}));
    let stack = parse_mathml(
        "<math><mstack><msrow position=\"1\"><mn>1</mn></msrow>\
         <msline position=\"1\" length=\"2\"/><msgroup position=\"2\" shift=\"-1\">\
         <msrow position=\"1\"><mn>3</mn></msrow></msgroup>\
         <mscarries position=\"2\" location=\"nw\"><mn>4</mn></mscarries></mstack></math>",
    );
    let stack = &stack["fields"]["value"][0];
    assert_eq!(stack["class"], "Math::Function::Stackrel");
    assert!(stack["fields"].get("options").is_none());
    let rows = stack["fields"]["parameter_one"]["fields"]["value"]
        .as_array()
        .unwrap();
    assert_eq!(rows[0]["fields"]["options"], json!({"position": 1}));
    assert_eq!(
        rows[1]["fields"]["options"],
        json!({"position": 1, "length": 2})
    );
    assert_eq!(
        rows[2]["fields"]["options"],
        json!({"position": 2, "shift": -1})
    );
    assert_eq!(
        rows[2]["fields"]["parameter_one"][0]["fields"]["options"],
        json!({"position": 1})
    );
    assert_eq!(
        rows[3]["fields"]["options"],
        json!({"position": 2, "location": "nw"})
    );
    // A malformed integer spelling is dropped, as mml's Integer cast yields nil.
    let malformed =
        parse_mathml("<math><mstack><msrow position=\"abc\"><mn>1</mn></msrow></mstack></math>");
    let row = &malformed["fields"]["value"][0]["fields"]["parameter_one"];
    assert!(row["fields"].get("options").is_none());
}

#[test]
fn reader_applies_mathvariant_to_mn_mtext_and_ms() {
    let token =
        |source: &str| parse(source, "mathml", &json!({})).unwrap()["fields"]["value"][0].clone();
    let text = json!({
        "class": "Math::Function::Text",
        "fields": {"parameter_one": "A", "lang": null}
    });
    assert_eq!(
        token("<math><mtext mathvariant=\"bold-fraktur\">A</mtext></math>"),
        json!({
            "class": "Math::Function::FontStyle::BoldFraktur",
            "fields": {"parameter_one": text, "parameter_two": "bold-fraktur"}
        })
    );
    let number = json!({
        "class": "Math::Number",
        "fields": {"base": null, "mini_sub_sized": false, "mini_sup_sized": false, "value": "1"}
    });
    assert_eq!(
        token("<math><mn mathvariant=\"bold\">1</mn></math>"),
        json!({
            "class": "Math::Function::FontStyle::Bold",
            "fields": {"parameter_one": number, "parameter_two": "bold"}
        })
    );
    let ms = token("<math><ms mathvariant=\"italic\">x</ms></math>");
    assert_eq!(ms["class"], "Math::Function::FontStyle::Italic");
    assert_eq!(ms["fields"]["parameter_two"], "italic");
    assert_eq!(ms["fields"]["parameter_one"]["class"], "Math::Function::Ms");
    assert_eq!(
        ms["fields"]["parameter_one"]["fields"]["parameter_one"],
        "x"
    );
    // No attribute, or a spelling outside the font-style table: unchanged.
    assert_eq!(token("<math><mtext>A</mtext></math>"), text);
    assert_eq!(
        token("<math><mtext mathvariant=\"BoLd\">A</mtext></math>"),
        text
    );
}

#[test]
fn reader_keeps_mspace_extents_and_background() {
    let token =
        |source: &str| parse(source, "mathml", &json!({})).unwrap()["fields"]["value"][0].clone();
    assert_eq!(
        token("<math><mspace width=\"50px\" height=\"20px\" depth=\"5px\"/></math>"),
        json!({
            "class": "Math::Function::Mspace",
            "fields": {"width": "50px", "height": "20px", "depth": "5px"}
        })
    );
    assert_eq!(
        token("<math><mspace width=\"1em\"/></math>"),
        json!({
            "class": "Math::Function::Mspace",
            "fields": {"width": "1em", "height": null, "depth": null}
        })
    );
    assert_eq!(
        token("<math><mspace width=\"50px\" mathbackground=\"red\"/></math>"),
        json!({
            "class": "Math::Function::Color",
            "fields": {
                "parameter_one": {"class": "Math::Function::Text", "fields": {"parameter_one": "red", "lang": null}},
                "parameter_two": {"class": "Math::Function::Mspace", "fields": {"width": "50px", "height": null, "depth": null}},
                "options": {"backgroundcolor": true}
            }
        })
    );
    // An authored empty extent stays the empty string, as the Ruby gem keeps it.
    assert_eq!(
        token("<math><mspace width=\"\"/></math>"),
        json!({
            "class": "Math::Function::Mspace",
            "fields": {"width": "", "height": null, "depth": null}
        })
    );
    // A break mspace keeps the linebreak node.
    let br = token("<math><mspace linebreak=\"newline\"/></math>");
    assert_eq!(br["class"], "Math::Function::Linebreak");
    assert_eq!(br["fields"]["attributes"]["linebreak"], "newline");
}

#[test]
fn mfenced_carries_the_default_comma_separator() {
    let options = |source: &str| {
        parse(source, "mathml", &json!({})).unwrap()["fields"]["value"][0]["fields"]["options"]
            .clone()
    };

    assert_eq!(
        options("<math><mfenced><mi>x</mi><mn>1</mn></mfenced></math>"),
        json!({"separators": ","})
    );
    assert_eq!(
        options("<math><mfenced separators=\"\"><mi>x</mi><mn>1</mn></mfenced></math>"),
        json!({"separators": ""})
    );
    assert_eq!(
        options("<math><mfenced separators=\";\"><mi>x</mi><mn>1</mn></mfenced></math>"),
        json!({"separators": ";"})
    );
}

#[test]
fn reader_applies_mathcolor_and_mathbackground_on_any_element() {
    let first =
        |source: &str| parse(source, "mathml", &json!({})).unwrap()["fields"]["value"][0].clone();
    let symbol = json!({"class": "Math::Symbols::Symbol", "fields": {"value": "x"}});
    let color = |name: &str, content: Value| {
        json!({
            "class": "Math::Function::Color",
            "fields": {
                "parameter_one": {"class": "Math::Function::Text", "fields": {"parameter_one": name, "lang": null}},
                "parameter_two": content
            }
        })
    };
    // The colour attribute wraps a token on any element.
    assert_eq!(
        first("<math><mi mathcolor=\"red\">x</mi></math>"),
        color("red", symbol.clone())
    );
    // The legacy `color` spelling is read as MathJax reads it.
    assert_eq!(
        first("<math><mi color=\"blue\">x</mi></math>"),
        color("blue", symbol.clone())
    );
    // The background attribute paints the element's own panel.
    let background = first("<math><mi mathbackground=\"yellow\">x</mi></math>");
    assert_eq!(background["class"], "Math::Function::Color");
    assert_eq!(
        background["fields"]["options"],
        json!({"backgroundcolor": true})
    );
    assert_eq!(background["fields"]["parameter_two"], symbol);
    let legacy = first("<math><mi background=\"green\">x</mi></math>");
    assert_eq!(
        legacy["fields"]["options"],
        json!({"backgroundcolor": true})
    );
    // A fraction takes the colour over both children and its rule.
    let fraction = first("<math><mfrac mathcolor=\"blue\"><mi>x</mi><mi>y</mi></mfrac></math>");
    assert_eq!(fraction["class"], "Math::Function::Color");
    assert_eq!(
        fraction["fields"]["parameter_two"]["class"],
        "Math::Function::Frac"
    );
    // An mrow keeps the mstyle conversion plurimath#477 needs.
    let row = first("<math><mrow mathcolor=\"green\"><mi>x</mi><mi>y</mi></mrow></math>");
    assert_eq!(row["class"], "Math::Function::Color");
    // The `mathcolor`/`mathbackground` attributes the mstyle conversion
    // already reads stay single wrappers.
    let style =
        first("<math><mstyle mathcolor=\"red\" mathbackground=\"blue\"><mi>x</mi></mstyle></math>");
    assert_eq!(style["class"], "Math::Function::Color");
    assert_eq!(style["fields"]["options"], json!({"backgroundcolor": true}));
    assert_eq!(
        style["fields"]["parameter_two"]["class"],
        "Math::Function::Color"
    );
}

#[test]
fn reader_keeps_mathsize_on_mstyle_tokens_and_the_root() {
    let first =
        |source: &str| parse(source, "mathml", &json!({})).unwrap()["fields"]["value"][0].clone();
    let styled = |hints: Value, content: Value| {
        json!({
            "class": "Math::Formula::Styled",
            "fields": {"hints": hints, "value": [content]}
        })
    };
    let symbol = json!({"class": "Math::Symbols::Symbol", "fields": {"value": "x"}});
    let mstyle = first("<math><mstyle mathsize=\"1.44em\"><mi>x</mi></mstyle></math>");
    assert_eq!(mstyle["class"], "Math::Formula::Styled");
    assert_eq!(mstyle["fields"]["hints"], json!({"mathsize": "1.44em"}));
    assert_eq!(
        mstyle["fields"]["value"][0]["class"],
        "Math::Formula::Mstyle"
    );
    let token = first("<math><mi mathsize=\"2em\">x</mi></math>");
    assert_eq!(token, styled(json!({"mathsize": "2em"}), symbol.clone()));
    // MathJax applies mathsize to the tokens, mspace, mstyle and math; the
    // other containers keep the conversion unchanged.
    let fraction = first("<math><mfrac mathsize=\"2em\"><mi>x</mi><mi>y</mi></mfrac></math>");
    assert_eq!(fraction["class"], "Math::Function::Frac");
    let root = parse(
        "<math mathsize=\"2em\"><mi>x</mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(root["class"], "Math::Formula");
    assert_eq!(
        root["fields"]["value"][0],
        styled(json!({"mathsize": "2em"}), symbol)
    );
}

#[test]
fn reader_applies_style_declarations() {
    let first =
        |source: &str| parse(source, "mathml", &json!({})).unwrap()["fields"]["value"][0].clone();
    // color, background-color and font-size read from the style attribute;
    // the background shorthand is not a paint declaration MathJax applies.
    let color = first("<math><mi style=\"color: #9933CC\">x</mi></math>");
    assert_eq!(color["class"], "Math::Function::Color");
    assert_eq!(
        color["fields"]["parameter_one"]["fields"]["parameter_one"],
        "#9933CC"
    );
    let background = first("<math><mi style=\"background-color: yellow\">x</mi></math>");
    assert_eq!(
        background["fields"]["options"],
        json!({"backgroundcolor": true})
    );
    let shorthand = first("<math><msqrt style=\"background: yellow\"><mi>x</mi></msqrt></math>");
    assert_eq!(shorthand["class"], "Math::Function::Sqrt");
    // font-size rides the mathsize hint, with a trailing !important stripped;
    // font-weight and font-style select the token's variant (MathJax maps a
    // single-character mi's italic default to bold-italic).
    let number = first("<math><mn style=\"font-size:24pt; font-weight:bold\">2</mn></math>");
    assert_eq!(number["class"], "Math::Function::FontStyle::Bold");
    assert_eq!(number["fields"]["parameter_two"], "bold");
    assert_eq!(
        number["fields"]["parameter_one"]["fields"]["hints"],
        json!({"mathsize": "24pt"})
    );
    let important = first("<math><mn style=\"font-size:0.71em !important\">2</mn></math>");
    assert_eq!(important["fields"]["hints"], json!({"mathsize": "0.71em"}));
    let bold_italic = first("<math><mi style=\"font-weight:bold\">x</mi></math>");
    assert_eq!(
        bold_italic["class"],
        "Math::Function::FontStyle::BoldItalic"
    );
    assert_eq!(bold_italic["fields"]["parameter_two"], "bold-italic");
    let text = first("<math><mtext style=\"font-style:italic\">A</mtext></math>");
    assert_eq!(text["class"], "Math::Function::FontStyle::Italic");
    // A single-character mi is italic by default: italic leaves it alone.
    let italic_mi = first("<math><mi style=\"font-style:italic\">x</mi></math>");
    assert_eq!(italic_mi["class"], "Math::Symbols::Symbol");
    // An explicit mathvariant wins over the style declarations.
    let explicit =
        first("<math><mi style=\"font-weight:bold\" mathvariant=\"normal\">x</mi></math>");
    assert_eq!(explicit["class"], "Math::Function::FontStyle::Normal");
    // The attributes win over the style declarations.
    let attr_wins = first("<math><mi mathcolor=\"red\" style=\"color: blue\">x</mi></math>");
    assert_eq!(
        attr_wins["fields"]["parameter_one"]["fields"]["parameter_one"],
        "red"
    );
}

#[test]
fn reader_keeps_a_hidden_subtree_as_a_visibility_hint() {
    let root = parse(
        "<math style=\"visibility: hidden;\"><mi>x</mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(root["class"], "Math::Formula");
    let hidden = &root["fields"]["value"][0];
    assert_eq!(hidden["class"], "Math::Formula::Styled");
    assert_eq!(hidden["fields"]["hints"], json!({"visibility": "hidden"}));
    assert_eq!(
        hidden["fields"]["value"][0]["class"],
        "Math::Symbols::Symbol"
    );
    // The root's colour and background ride the same hint carrier.
    let colored = parse(
        "<math style=\"color:#9933CC\" mathbackground=\"yellow\"><mi>x</mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        colored["fields"]["value"][0]["fields"]["hints"],
        json!({"mathcolor": "#9933CC", "mathbackground": "yellow"})
    );
    // A token's own hidden style wraps its conversion.
    let token = parse(
        "<math><mi style=\"visibility: hidden\">x</mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    assert_eq!(
        token["fields"]["value"][0]["fields"]["hints"],
        json!({"visibility": "hidden"})
    );
}

#[test]
fn writer_spells_styled_hints_back_as_an_mstyle() {
    let model = parse(
        "<math><mi style=\"font-size: 2em; color: red\">x</mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    let written = crate::writer::write(&model, "mathml", &json!({})).unwrap();
    assert!(written.contains("mathsize=\"2em\""), "{written}");
    assert!(written.contains("mathcolor=\"red\""), "{written}");
    let hidden = parse(
        "<math style=\"visibility: hidden\"><mi>x</mi></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    let written = crate::writer::write(&hidden, "mathml", &json!({})).unwrap();
    assert!(
        written.contains("style=\"visibility: hidden\""),
        "{written}"
    );
    // The other formats have no source spelling for the carrier yet.
    assert!(crate::writer::write(&model, "latex", &json!({})).is_err());
}

#[test]
fn mrow_mathvariant_is_kept_and_round_trips() {
    let source = "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">\
                  <mrow mathvariant=\"script\"><mi>R</mi><mi>N</mi></mrow></math>";
    let model = parse(source, "mathml", &json!({})).unwrap();
    let row = &model["fields"]["value"][0];
    assert_eq!(row["class"], "Math::Function::FontStyle::Script");
    assert_eq!(row["fields"]["parameter_two"], "script");
    assert_eq!(row["fields"]["parameter_one"]["class"], "Math::Formula");
    let written = crate::writer::write(&model, "mathml", &json!({})).unwrap();
    assert!(
        written.contains("<mrow mathvariant=\"script\">"),
        "{written}"
    );
    assert!(written.contains("<mi>R</mi>"), "{written}");
    assert!(written.contains("<mi>N</mi>"), "{written}");
    let reparsed = parse(&written, "mathml", &json!({})).unwrap();
    assert_eq!(
        reparsed["fields"]["value"], model["fields"]["value"],
        "{written}"
    );
    let latex = crate::writer::write(&model, "latex", &json!({})).unwrap();
    assert_eq!(latex.trim(), "\\mathcal{R N}");
    let asciimath = crate::writer::write(&model, "asciimath", &json!({})).unwrap();
    assert_eq!(asciimath.trim(), "mathcal(R N)");
}

#[test]
fn mrow_mathvariant_other_variants_round_trip() {
    for (variant, class, latex, asciimath) in [
        (
            "bold",
            "Math::Function::FontStyle::Bold",
            "\\mathbf{R N}",
            "mathbf(R N)",
        ),
        (
            "double-struck",
            "Math::Function::FontStyle::DoubleStruck",
            "\\mathbb{R N}",
            "mathbb(R N)",
        ),
        (
            "fraktur",
            "Math::Function::FontStyle::Fraktur",
            "\\mathfrak{R N}",
            "mathfrak(R N)",
        ),
    ] {
        let source = format!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">\
             <mrow mathvariant=\"{variant}\"><mi>R</mi><mi>N</mi></mrow></math>"
        );
        let model = parse(&source, "mathml", &json!({})).unwrap();
        let row = &model["fields"]["value"][0];
        assert_eq!(row["class"], class, "{variant}");
        assert_eq!(row["fields"]["parameter_two"], variant);
        let written = crate::writer::write(&model, "mathml", &json!({})).unwrap();
        assert!(
            written.contains(&format!("<mrow mathvariant=\"{variant}\">")),
            "{variant}: {written}"
        );
        let reparsed = parse(&written, "mathml", &json!({})).unwrap();
        assert_eq!(
            reparsed["fields"]["value"], model["fields"]["value"],
            "{variant}: {written}"
        );
        assert_eq!(
            crate::writer::write(&model, "latex", &json!({}))
                .unwrap()
                .trim(),
            latex,
            "{variant}"
        );
        assert_eq!(
            crate::writer::write(&model, "asciimath", &json!({}))
                .unwrap()
                .trim(),
            asciimath,
            "{variant}"
        );
    }
}

#[test]
fn styled_mrow_wraps_its_mathbackground_once() {
    let model = parse(
        "<math><mrow mathvariant=\"script\" mathbackground=\"red\">\
         <mi>R</mi><mi>N</mi></mrow></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    let row = &model["fields"]["value"][0];
    assert_eq!(row["class"], "Math::Function::FontStyle::Script");
    let color = &row["fields"]["parameter_one"];
    assert_eq!(color["class"], "Math::Function::Color");
    assert_eq!(color["fields"]["options"], json!({"backgroundcolor": true}));
    assert_eq!(color["fields"]["parameter_two"]["class"], "Math::Formula");
    let model = parse(
        "<math><mrow mathvariant=\"script\" mathcolor=\"green\">\
         <mi>R</mi><mi>N</mi></mrow></math>",
        "mathml",
        &json!({}),
    )
    .unwrap();
    let row = &model["fields"]["value"][0];
    assert_eq!(row["class"], "Math::Function::FontStyle::Script");
    assert_eq!(
        row["fields"]["parameter_one"]["class"],
        "Math::Function::Color"
    );
}
