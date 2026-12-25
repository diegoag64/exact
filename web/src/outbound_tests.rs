use crate::commands::selected;

#[test]
fn a_picture_is_shared_only_where_the_page_can_share_one() {
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/viewport/app.contract");
    let app = |action: &str| {
        r##"type Page = { canSharePictures: bool, canShare: bool, platform: string }
component App:
  resource page = exactPage() as shape Page
  action send:
    ACTION
  view:
    column:
      text "12 reviewed" id="report"
      button "Share" press=send
"##
        .replace("ACTION", action)
    };
    let findings = |action: &str| crate::check_source(&entry, &app(action));
    let picture = "share(files=[\"#report\"])";
    let text = "share(text=\"12 reviewed\")";
    for action in [
        format!(
            "if page.canSharePictures:\n      {picture}\n    elif page.canShare:\n      {text}"
        ),
        format!("if !page.canSharePictures:\n      {text}\n    else:\n      {picture}"),
        format!("if page.platform == \"ios\":\n      {picture}\n    else:\n      {text}"),
        format!("if \"ios\" == page.platform:\n      {picture}"),
        format!("if page.platform != \"web\":\n      if page.canShare:\n        {picture}"),
        format!("if page.platform == \"web\":\n      {text}\n    else:\n      {picture}"),
    ] {
        let found = findings(&action);
        assert!(found.is_empty(), "{action}\n{found:?}");
        let plan = contract::compile(&app(&action)).unwrap();
        let plan = crate::plan::Plan::new(&plan);
        assert_eq!(selected(&plan).outbound, action.contains(text), "{action}");
    }
    for action in [
            picture.to_owned(),
            format!("if page.canSharePictures:\n      {text}\n    {picture}"),
            format!("if page.canSharePictures:\n      {text}\n    else:\n      {picture}"),
            format!("if page.canShare:\n      {picture}"),
            format!("if page.platform == \"web\":\n      {picture}"),
            format!("if page.platform != \"web\":\n      {text}\n    else:\n      {picture}"),
            format!("if (page.canShare ? true : page.canSharePictures):\n      {picture}"),
            format!("if (page.canShare || page.canSharePictures):\n      {picture}"),
            format!("if (page.canShare && !page.canSharePictures):\n      {text}\n    else:\n      {picture}"),
            format!("if !(page.canShare ? false : page.canSharePictures):\n      {picture}"),
            format!("if (page.canShare ? \"ios\" : page.platform) == \"ios\":\n      {picture}"),
        ] {
            let found = findings(&action);
            assert!(
                matches!(&found[..], [one] if one.message.contains("`canSharePictures`")),
                "{action}\n{found:?}"
            );
        }
}

#[test]
fn a_refused_share_or_link_says_why_and_a_closed_sheet_says_nothing() {
    let said = crate::tests::run_js(&format!(
        r#"{}
const said=[],turn=(share,active=true)=>Object.defineProperty(globalThis,'navigator',{{configurable:true,value:{{share,userActivation:{{isActive:active}}}}}});
globalThis.location={{href:'https://app.example/'}};console.warn=line=>said.push(line);
const fails=name=>async()=>{{throw Object.assign(Error('Denied'),{{name}})}};
const share=(raw,...given)=>{{turn(...given);outbound(['share',null,'Invite',raw])}};
share('/a',fails('AbortError'));share('/b',async()=>{{}});
share('/c',fails('NotAllowedError'));await new Promise(r=>setTimeout(r));
share('/d',undefined);share('/e',undefined,false);share('https://me:secret@app.example/');
console.log(said.join('\n'));"#,
        include_str!("outbound.js")
    ));
    assert_eq!(
            String::from_utf8(said).unwrap(),
            "share did nothing. NotAllowedError: Denied\n\
             share did nothing. This browser has no share sheet. Offer copyText where canShare of exactPage() is false.\n\
             share did nothing. Call it directly from a press.\n\
             share did nothing. Pass a whole http or https URL.\n"
        );
}

#[test]
fn only_a_share_that_runs_on_the_web_with_files_asks_the_app_for_them() {
    let shares = |call: &str| {
        let source = r##"type Page = { canShareFiles: bool, canSharePictures: bool }
component App:
  resource page = exactPage() as shape Page
  state paths = ["app:/data/report.pdf"]
  action send:
    CALL
  view:
    button "Share" id="card" press=send
"##;
        let plan = contract::compile(&source.replace("CALL", call)).unwrap();
        let mut plan = crate::plan::Plan::new(&plan);
        let shares = super::shares_files(&plan);
        plan.facts.modules.shares_files = shares;
        // A page that shares no files pays nothing for those that do.
        assert_eq!(
            super::script(&plan).contains("shareFiles"),
            shares,
            "{call}"
        );
        assert_eq!(super::script(&plan).contains("paths"), shares, "{call}");
        shares
    };
    let html = r#"html=(page.canShareFiles ? "<b>Yes</b>" : "<i>No</i>")"#;
    for call in [
        "share(files=paths)".to_owned(),
        "if page.canShareFiles:\n      share(title=\"Report\", files=paths)".into(),
        format!("share(text=\"Report\", files=paths, {html})"),
    ] {
        assert!(shares(&call), "{call}");
    }
    for call in [
        "share(text=\"Report\")".to_owned(),
        format!("share(text=\"Report\", {html})"),
        "if page.canSharePictures:\n      share(files=[\"#card\"])".into(),
    ] {
        assert!(!shares(&call), "{call}");
    }
}

#[test]
fn a_share_of_files_waits_for_the_app_and_says_why_it_did_nothing() {
    let login = |on| super::select_template(include_str!("outbound.js"), "login", on);
    let said = |on, script: &str| {
        let said = crate::tests::run_js(&format!(
            r#"{}
globalThis.location={{href:'https://app.example/'}};console.warn=line=>console.log(line);
let answer=paths=>paths.map(path=>new File([],path)),accountGen=0,accountHold=false;
const $modReady=Promise.resolve({{dataSources:async()=>({{shareFiles:answer&&(paths=>answer(paths))}})}});
Object.defineProperty(globalThis,'navigator',{{configurable:true,value:{{
  canShare:data=>data.files.every(file=>file.name.endsWith('.pdf')),
  share:async data=>console.log(JSON.stringify({{...data,files:data.files?.map(file=>file.name)}})),
}}}});
let text=null;
const share=async(...paths)=>{{outbound(['share','Report',text,null,paths]);await new Promise(r=>setTimeout(r))}};
{script}"#,
            login(on)
        ));
        String::from_utf8(said).unwrap()
    };
    assert_eq!(
        said(
            false,
            "await share('app:/a.pdf','app:/b.pdf');await share();\
                 text='Late';await share();text=null;await share('app:/a.exe');await share('#card');\
                 for(const given of [[],[undefined],'x',null]){answer=()=>given;await share('app:/a.pdf')}\
                 answer=null;await share('app:/a.pdf');"
        ),
        r#"{"title":"Report","files":["app:/a.pdf","app:/b.pdf"]}
share did nothing. There is no file to share.
{"title":"Report","text":"Late"}
share did nothing. Error: This browser cannot share these files. Offer saveFile where canShareFiles of exactPage() is false.
share did nothing. Error: The web cannot share a picture of an element.
share did nothing. Error: Return a File for each path from shareFiles.
share did nothing. Error: Return a File for each path from shareFiles.
share did nothing. Error: Return a File for each path from shareFiles.
share did nothing. Error: Return a File for each path from shareFiles.
share did nothing. Error: Provide shareFiles on app-sources.
"#
    );
    // The files of one login never reach the sheet of the next.
    assert_eq!(
        said(
            true,
            "answer=async paths=>{accountGen++;return paths.map(path=>new File([],path))};\
                 await share('app:/a.pdf');"
        ),
        "share did nothing. Error: login changed\n"
    );
}
