//! The intent of a widget with a `configuration`, whose parameters are the rows of the Edit
//! Widget sheet (LLP 1126.000 D12).
use super::declared::literal;
use contract::{Configuration, Widget};
use std::fmt::Write as _;

/// iOS saves the generated identifiers. Encode each non-alphanumeric byte, including the
/// escape character, so names stay distinct even when Swift considers two strings equal.
fn name(text: &str) -> String {
    let mut name = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() {
            name.push(byte as char);
        } else {
            let _ = write!(name, "_{byte:02x}");
        }
    }
    name
}

pub(super) fn intent(widget: &Widget) -> String {
    format!("Choices_{}", name(&widget.kind))
}

/// The intent of `widget`, with one `AppEnum` for each parameter.
pub(super) fn swift(widget: &Widget, configuration: &Configuration) -> String {
    let kind = name(&widget.kind);
    let (mut enums, mut rows, mut chosen) = (String::new(), String::new(), String::new());
    for parameter in &configuration.parameters {
        let (field, title) = (&parameter.name, literal(&parameter.title));
        let (mut cases, mut titles) = (String::new(), String::new());
        let mut values = String::new();
        for (value, title) in &parameter.values {
            let case = name(value);
            let _ = writeln!(cases, "  case v{case}");
            let _ = writeln!(values, "    case .v{case}: {}", literal(value));
            let _ = writeln!(titles, "    .v{case}: {},", literal(title));
        }
        let _ = write!(
            enums,
            "enum Choice_{kind}_{field}: String, AppEnum {{\n{cases}\
             \x20 var value: String {{ switch self {{\n{values}  }} }}\n\
             \x20 static let typeDisplayRepresentation: TypeDisplayRepresentation = {title}\n\
             \x20 static let caseDisplayRepresentations: [Self: DisplayRepresentation] = [\n{titles}  ]\n\
             }}\n"
        );
        let default = name(&parameter.default);
        let _ = writeln!(
            rows,
            "  @Parameter(title: {title}, default: .v{default}) var choice_{field}: Choice_{kind}_{field}?"
        );
        let _ = writeln!(chosen, "    (\"{field}\", choice_{field}?.value),");
    }
    let title = &configuration.title;
    let description = configuration.description.as_ref().unwrap_or(title);
    format!(
        "{enums}struct {}: WidgetConfigurationIntent, WidgetChoices {{\n\
         \x20 static let title: LocalizedStringResource = {}\n\
         \x20 static let description = IntentDescription({})\n{rows}\
         \x20 var choices: [(String, String?)] {{ [\n{chosen}  ] }}\n\
         }}\n",
        intent(widget),
        literal(title),
        literal(description),
    )
}
