const ears=new AbortController(),picks=r._picks=new Map();
picks.site=k=>/^n?(/*control.sites*/)(?!\d)/.exec(k)?.[1];
picks.end=()=>{ears.abort();r._picks=null;};
for(const type of ['input','change'])r.addEventListener(type,e=>{
  if(!e.isTrusted)return;
  const n=e.target,at=picks.site(n.dataset.k??n.dataset.x),p=at&&picks.get(n)||{};
  picks.delete(n);
  picks.set(n,p);
  if(at){p[type]=picks.wake=1;p.at=at;p.value=n[p.key=n.type==='checkbox'?'checked':'value'];}
},{signal:ears.signal});
document.addEventListener('readystatechange',picks.end,{once:true});
