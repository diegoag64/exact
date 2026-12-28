// A tab runs what it shows as this page, so HTML, SVG, XML and any unknown type go to a download.
const shownTypes=/^(application\/pdf|text\/plain|image\/(png|jpeg|gif|webp|avif|bmp)|(audio|video)\/[\w.+-]+)$/;
function showFile([path,title]){
  const refuse=why=>console.warn('showFile did nothing. '+why),idle=()=>navigator.userActivation?.isActive===false;
  if(idle())return refuse('Call it directly from a press.');
  if(!path.startsWith('app:/'))return refuse('Name a file of the app, such as app:/data/plan.pdf.');
  filesToShare([path]).then(([file])=>{
    const type=file.type.split(';')[0].trim().toLowerCase();
    // The browser blocks a tab once the press has expired. A player and a PDF viewer read the
    // address again, so it lasts as long as this page.
    if(shownTypes.test(type)&&!idle()){
      const url=URL.createObjectURL(new Blob([file],{type:type+(type==='text/plain'?';charset=utf-8':'')}));
      // `noopener` would answer null for an open tab too, and hide that the browser blocked one.
      const tab=window.open(url,'_blank');
      if(tab)return void(tab.opener=null);
      URL.revokeObjectURL(url);
    }
    const link=document.createElement('a'),end=file.name.match(/\.[^.]+$/)?.[0]??'';
    link.href=URL.createObjectURL(new Blob([file],{type:'application/octet-stream'}));
    link.download=title?title.toLowerCase().endsWith(end.toLowerCase())?title:title+end:file.name;
    link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),60000);
  }).catch(refuse);
}
