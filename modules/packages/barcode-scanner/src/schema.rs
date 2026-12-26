//! A live camera view that reports the codes it sees (LLP 1172.008.000 §3.5).
use super::*;

pub const PACKAGE_ID: &str = "@exact/barcode-scanner";

/// The names of the Barcode Detection API (<https://wicg.github.io/shape-detection-api/>).
const FORMATS: [&str; 13] = [
    "aztec",
    "codabar",
    "code_39",
    "code_93",
    "code_128",
    "data_matrix",
    "ean_8",
    "ean_13",
    "itf",
    "pdf417",
    "qr_code",
    "upc_a",
    "upc_e",
];

pub fn schema() -> ModuleSchema {
    let (interface, _) =
        parse::read(include_str!("../module.contract"), PACKAGE_ID).expect("scanner interface");
    let mut schema = interface.schema;
    schema.kind = ModuleKind::FirstParty;
    schema.version = env!("CARGO_PKG_VERSION").into();
    schema.doc = "A live camera view that reports the codes it sees.".into();
    let enumeration = |name: &str, members: &[&str], doc: &str| EnumDecl {
        name: name.into(),
        members: members.iter().map(|&m| m.into()).collect(),
        doc: doc.into(),
    };
    schema.enums = vec![
        enumeration("BarcodeFormat", &FORMATS, "A kind of barcode."),
        enumeration(
            "ScannerReason",
            &["denied", "missing", "failed"],
            "No permission, no camera, or a camera that does not start.",
        ),
    ];
    let provider = &mut schema.providers[0];
    provider.default_for_targets = vec![Target::Ios];
    provider.targets = Target::ALL
        .into_iter()
        .map(|target| {
            let supported = target == Target::Ios;
            TargetSupport {
                target,
                supported,
                min_os: None,
                binding: supported.then(|| "AVCaptureMetadataOutput".into()),
                refusal_reason: (!supported).then(|| {
                    "The live scanner runs on iOS. Offer a text field for the code here.".into()
                }),
                predicates: vec![],
                receipt_class: ReceiptClass::Attended,
            }
        })
        .collect();
    let slice = &mut schema.slices[0];
    slice.link_unit = "exact_pkg_barcode_scanner_core".into();
    slice
        .contributions
        .push(BundleContribution::AdapterSources {
            target: Target::Ios,
            paths: vec![
                "swift/BarcodeScanner.swift".into(),
                "swift/Camera.swift".into(),
                "swift/Sightings.swift".into(),
            ],
        });
    schema
}

pub(super) fn provider(plan: &exact_plan::Plan, target: Target) -> Result<ModuleSchema, String> {
    let declaration = include_bytes!("../../../registry/declarations/barcode-scanner.json");
    let placed = standard_view(PACKAGE_ID).is_some_and(|v| v.placed(plan, declaration));
    if target != Target::Ios || !placed {
        return Err(format!(
            "Recompile for iOS with the installed {PACKAGE_ID} schema."
        ));
    }
    Ok(schema())
}
