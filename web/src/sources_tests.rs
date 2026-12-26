#[test]
fn seeded_keyed_resource_hooks_require_exactly_one_anchor() {
    let plan = contract::compile(include_str!(
        "../../apps/web-fixture/src3-items/app.contract"
    ))
    .unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let runtime = crate::mutation::plan_transaction(&plan);
    let wire = |runtime| super::wire(&plan, runtime, &Default::default(), false, false);
    let wired = wire(runtime.clone()).unwrap();
    assert!(wired.contains("familyRows(resources[row?.family])"));
    assert!(!wired.contains("mutation.due=sample()"));
    assert!(!wired.contains("scan("));
    for anchor in [
        "function gates(){",
        super::GATES_END,
        "turn(apply({failure:['error',turn.error.message,'']}))",
    ] {
        for replacement in [String::new(), anchor.repeat(2)] {
            assert!(wire(runtime.replace(anchor, &replacement)).is_err());
        }
    }
}
#[test]
fn seeded_source_runtime_hooks_refuse_missing_text() {
    let plan =
        contract::compile(include_str!("../../apps/web-fixture/sources/app.contract")).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let runtime = crate::mutation::full_transaction();
    let wire = |runtime| super::wire(&plan, runtime, &Default::default(), false, false);
    assert!(wire(runtime.clone()).is_ok());
    for hook in [
        "release();scan(true);verdict='Accepted';",
        "forced.clear();scan(false);verdict=",
        "}schedule();return verdict;",
        "turn(apply({failure:['error',turn.error.message,'']}))",
        "function scalar(",
        "function snapshot(",
    ] {
        assert!(runtime.contains(hook));
        assert!(wire(runtime.replace(hook, "missing")).is_err(), "{hook}");
    }
}

#[test]
fn a_page_that_tells_what_is_current_needs_a_turn_with_its_scene() {
    let source = include_str!("../../apps/web-fixture/turn-shop/app.contract")
        .replace("${pending(products)}", "${current(products)}");
    let compiled = contract::compile(&source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    let turn = crate::mutation::plan_transaction(&plan);
    let wire = |turn| super::wire(&plan, turn, &Default::default(), false, false);
    // This page updates the leaves of its rows, so it has a statement of its own.
    let error = wire(turn.clone()).unwrap_err();
    assert_eq!(error, "The turn prepares no scene");
    let wired = wire(crate::leaf_updates::turn(&plan, turn).unwrap()).unwrap();
    assert!(wired.contains("$settled();prepared=leafPrepare(saved.slots,view);"));

    // The turn of a page that recovers without its gates takes a second argument.
    let source = r#"source report() -> bool:
  url "https://rows.example/report"
source save() -> bool:
  url "https://rows.example/save"
  method "POST"
component App:
  resource ready = report()
  mutation saved as shape bool
  action keep:
    send saved = save()
  view:
    column:
      text (current(ready) ? "current" : "old")
      button "Save" press=keep
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    plan.facts.covered_regions.set(true);
    let turn = crate::mutation::plan_transaction(&plan);
    let wired = super::wire(&plan, turn, &Default::default(), false, false).unwrap();
    let turn = wired.split_once("function turn(body,retry){").unwrap().1;
    assert!(turn.contains("$settled();prepared=view();"));
}

#[test]
fn field_defaults_project_only_declared_own_module_properties() {
    let source = r#"type Row = { __proto__: string = "ok", pin: bool = true }
component App:
  resource item = load() as shape Row
  view:
    text item.__proto__
"#;
    let compiled = contract::compile(source).unwrap();
    let mut plan = crate::plan::Plan::new(&compiled);
    let [module, plain] = ["app.mjs", ""].map(|asset| {
        plan.facts.app_module.asset_path = asset.into();
        super::decode(&plan, plan.resources[0].ty, "item", None).unwrap()
    });
    let script = format!(
        r#"{}
        for (const decode of [item=>{module}, item=>{plain}]) {{
          let reads=0;
          const item={{
            get extra(){{throw Error('unrequested getter')}},
            get pin(){{if(++reads>1)throw Error('read twice');return false}}
          }};
          const first=decode(item);
          if(first[0]!=='ok'||first[1]!==false||reads!==1)throw Error(first);
          Object.defineProperty(item,'__proto__',{{value:'own'}});
          Object.defineProperty(item,'pin',{{value:undefined}});
          const second=decode(item);
          if(second[0]!=='own'||second[1]!==true)throw Error(second);
          const json=decode(JSON.parse('{{"__proto__":"json"}}'));
          if(json[0]!=='json'||json[1]!==true)throw Error(json);
          let late=false, rejected=false;
          try {{decode({{['__proto__']:0,get pin(){{late=true;return true}}}})}}
          catch {{rejected=true}}
          if(!rejected||late)throw Error('expected decoding to stop at the first invalid field');
        }}"#,
        super::helpers(&plan),
    );
    crate::tests::run_js(&script);
}
