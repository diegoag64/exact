// The app's module holds the files. It can answer at once or with a promise.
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
