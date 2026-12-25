/*files{*/// The app's module holds the files. It can answer at once or with a promise.
async function filesToShare(paths){
  if(paths.some(path=>path[0]==='#'))throw Error('The web cannot share a picture of an element.');
  /*login{*/if(accountHold)throw Error('login changed');
  const gen=accountGen,still=()=>{if(gen!==accountGen)throw Error('login changed')};
  /*}else{*//*}login*/const app=await(await $modReady).dataSources();
  /*login{*/still();
  /*}else{*//*}login*/if(!app.shareFiles)throw Error('Provide shareFiles on app-sources.');
  const files=await app.shareFiles(paths);
  /*login{*/still();
  /*}else{*//*}login*/if(!(Array.isArray(files)&&files.length===paths.length&&files.every(file=>file instanceof File)))throw Error('Return a File for each path from shareFiles.');
  return files;
}
/*}else{*//*}files*/// Check the browser's parsed destination and never print a refused URL.
function outbound([method,title,text,raw/*files{*/,paths/*}else{*//*}files*/]){
  const refuse=why=>console.warn(method+' did nothing. '+why);
  if(navigator.userActivation?.isActive===false)return refuse('Call it directly from a press.');
  try{
    const data={};
    if(title!=null)data.title=title;
    if(text!=null)data.text=text;
    if(raw!=null){
      const url=/^(https?:\/\/[^/]|\/(?!\/))/i.test(raw)&&!/[\\\u0000-\u0020\u007f]/.test(raw)&&new URL(raw,location.href);
      if(!['https:','http:'].includes(url.protocol)||url.username||url.password)throw 0;
      data.url=url.href;
    }
    if(method==='openURL'){
      if(data.url)window.open(data.url,'_blank','noopener,noreferrer');
    }else if(navigator.share){
      /*files{*/if(paths&&!paths.length&&!text&&!raw)return refuse('There is no file to share.');
      /*}else{*//*}files*/// Closing the sheet rejects with an AbortError.
      /*files{*/(paths?.length?filesToShare(paths).then(files=>{
        data.files=files;
        if(!navigator.canShare?.(data))throw Error('This browser cannot share these files. Offer saveFile where canShareFiles of exactPage() is false.');
        return navigator.share(data);
      }):/*}else{*//*}files*/navigator.share(data)/*files{*/)/*}else{*//*}files*/.catch(e=>e.name==='AbortError'||refuse(e));
    }else refuse('This browser has no share sheet. Offer copyText where canShare of exactPage() is false.');
  }catch{refuse('Pass a whole http or https URL.');}
}
