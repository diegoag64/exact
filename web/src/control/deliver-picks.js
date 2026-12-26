function deliverPicks(){
  const picks=r._picks;
  if(!picks)return;
  picks.end();
  for(const [n,p] of picks){
    p.run?.();
    p.run=null;
    for(const type of ['input','change'])if(p[type]&&n['on'+type]&&r.contains(n)/*control.same*/){
      n[p.key]=p.value;
      n.dispatchEvent(new Event(type,{bubbles:true}));
    }
  }
}
