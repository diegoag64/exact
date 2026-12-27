//! An app that chooses the canonical renderer gets Exact's one look for a button that has none of
//! its own (LLP 1172.023.007 D7).

use crate::exact_runner::{DataError, DataSource, Kernel, Runner, Value};
use exact_kernel_style::{Dimension, NodeType, StyleProps};
use std::path::PathBuf;

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

struct App(PathBuf);

impl App {
    fn new(name: &str, renderer: &str, column: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("exact-drawn-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = format!(
            r#"{{"name": "A", "app": {{"id": "com.example.a", "name": "A"}}, "renderer": "{renderer}"}}"#
        );
        std::fs::write(dir.join("app.json"), manifest).unwrap();
        let source = format!(
            "style Wide:\n  padding-left=40\n\ncomponent App:\n  view:\n    column:\n{column}"
        );
        std::fs::write(dir.join("app.contract"), source).unwrap();
        Self(dir)
    }

    fn page(&self) -> PathBuf {
        self.0.join("app.contract")
    }

    /// The node with the test id `at`.
    fn at(&self) -> (NodeType, StyleProps) {
        let plan = contract::compile_path(&self.page()).unwrap();
        let kernel = Kernel::with_monospace();
        let runner = Runner::boot(plan, NoData, kernel, Default::default(), "/").unwrap();
        let kernel = runner.kernel();
        let node = kernel.node_by_key(kernel.find_by_test_id("at")[0]).unwrap();
        (node.node_type, node.style.clone())
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn button(attrs: &str) -> String {
    format!("      button testId=\"at\" {attrs}:\n        text \"Save\"\n")
}

#[test]
fn an_unstyled_button_is_a_box_with_the_one_look() {
    let app = App::new("platform", "platform", &button("width=90"));
    assert_eq!(app.at().0, NodeType::Control);
    let app = App::new("canonical", "canonical", &button("width=90"));
    let (kind, style) = app.at();
    assert_eq!(kind, NodeType::Pressable);
    assert_eq!(style.width, Dimension::Points(90.));
    assert_eq!(style.padding_left, Dimension::Points(14.));
    let filled = App::new("filled", "canonical", &button("buttonStyle=\"filled\""));
    let (kind, prominent) = filled.at();
    assert_eq!(kind, NodeType::Pressable);
    assert_ne!(prominent.background_color, style.background_color);
}

#[test]
fn what_the_author_says_wins() {
    let app = App::new("class", "canonical", &button("class=Wide margin-top=3"));
    let style = app.at().1;
    assert_eq!(style.padding_left, Dimension::Points(40.));
    assert_eq!(style.padding_right, Dimension::Points(14.));
    let app = App::new("bare", "canonical", &button("appearance=\"none\""));
    assert_eq!(app.at().1.padding_left, Dimension::Points(0.));
}

#[test]
fn an_alerts_buttons_stay_the_platforms() {
    let alert = "      dialog(id=\"ask\", role=\"alertdialog\", aria-label=\"Sure?\"):\n        text \"It goes.\"\n        button(commandfor=\"ask\", command=\"close\", testId=\"at\"):\n          text \"OK\"\n";
    let app = App::new("alert", "canonical", alert);
    assert_eq!(app.at().0, NodeType::Control);
}

#[test]
fn a_host_that_cannot_draw_it_refuses_the_app() {
    let app = App::new("host", "canonical", &button(""));
    let compiled = |host| contract::compile_path_ported_for_target(&app.page(), host);
    for host in ["ios", "macos"] {
        assert!(compiled(host).is_ok(), "{host}");
    }
    for host in ["android", "linux", "windows"] {
        let refused = compiled(host).err().unwrap();
        assert!(
            refused[0].message.contains("`renderer`"),
            "{host}: {refused:?}"
        );
    }
}
