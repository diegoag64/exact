function attachAtomPress(n,run){
  // The label takes the press before the text and the row around it, as a button inside it would.
  function press(e){
    const label=e.target.closest('[data-exact-atom-press]');
    if(!label)return;
    if(e.type==='keydown'){
      if(e.repeat||e.key!=='Enter'&&(e.key!==' '||label.getAttribute('role')!=='button'))return;
      e.preventDefault();
    }
    e.stopPropagation();
    run({target:n,stopPropagation(){},
      detail:[...JSON.parse(label.dataset.exactAtomPress),e.shiftKey,e.ctrlKey,e.altKey,e.metaKey]});
  }
  n.addEventListener('click',press,true);
  n.addEventListener('keydown',press,true);
}
