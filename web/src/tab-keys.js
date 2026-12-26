/*widgets{*/function arrows(e){/*}else{*//*fragment{*/r/*}else{*/document/*}fragment*/.addEventListener("keydown",e=>{/*}widgets*/
/*fragment{*/const document=r.getRootNode();/*}else{*//*}fragment*/
let i=["ArrowUp","ArrowLeft","ArrowDown","ArrowRight"/*ends{*/,"Home",0,"End"/*}else{*//*}ends*/].indexOf(e.key);
if(i<0||e.defaultPrevented||e.exactTabs||e.shiftKey||e.altKey||e.metaKey||e.ctrlKey/*grid{*/&&i<4/*}else{*//*}grid*/||e.isComposing||e.keyCode==229)return;
let n=e.target,p=/*roving{*/group(n)/*}else{*/n.closest?.("[role=tablist]")/*}roving*/;
/*menus{*/const menu=opens(n);
const enters=/*ends{*/i<4&&/*}else{*//*}ends*/!(i%2)&&!(p&&takes(p,i))&&automatic(menu)&&!n.closest('[data-exact-key],[data-exact-keyup],[aria-disabled=true]');
if(enters)p=menu;/*}else{*//*}menus*/
if(!p||/*widgets{*/(i>3?p.role!="menu"&&!supplied(p):!takes(p,i))/*}else{*//*ends{*/i>3&&p.role!="menu"||/*}else{*//*}ends*//*roving{*/!takes(p,i)/*}else{*/!(i%2)!=(p.ariaOrientation=="vertical")/*}roving*//*}widgets*/||n!=document.activeElement||n.isContentEditable)return;
/*fragment{*/
if(!r.isConnected||!r.contains(p)||(n.closest('[data-exact-tabs]')??r.host)!==h)return;
e.exactTabs=1;
/*}else{*//*}fragment*/
/*guarded{*/if(p.hasAttribute('data-exact-key'))return;/*}else{*//*}guarded*/
/*menus{*/if(enters){
    e.preventDefault();
    const open=()=>automatic(p=opens(n))&&p.matches(':popover-open'),aim=()=>{last=i?null:p;};
    function arrow(){
        if(open())return aim();
        let click;
        const remember=e=>click=e;
        root.addEventListener('click',remember,{capture:true,once:true});
        n.click();
        root.removeEventListener('click',remember,true);
        if(click&&open())aim();
        else if(click?.defaultPrevented)click._exactArrow=arrow;
    }
    if(!open())return arrow();
    aim();
    opened=p;
    return update(p);
}/*}else{*//*}menus*/
/*grid{*/if(p.role=="grid"){
    const l=reach(p,n,i,e.ctrlKey).find(l=>l&&eligible(l));
    if(l===n)l.scrollIntoView({block:"nearest"});
    else l?.focus();
    if(l===document.activeElement)e.preventDefault();
    return;
}
if(e.ctrlKey)return;
/*}else{*//*}grid*/
/*roving{*/let m=members(p);/*}else{*/
let m=[...p.querySelectorAll("[role=tab]:is(button:enabled,a[href]):not(:scope [role=tablist] *,dialog:not([open]) *)")];
/*}roving*/
/*ends{*/if(i>3){
    if(!m.includes(n))return;
    const item=i<5?m.find(eligible):m.findLast(eligible);
    if(!item)return;
    if(item===n)item.scrollIntoView({block:"nearest"});
    else item.focus();
    if(item===document.activeElement)e.preventDefault();
    return;
}/*}else{*//*}ends*/
if(i<2!=(i%2&&getComputedStyle(p).direction=="rtl"))m.reverse();
for(let j=m.indexOf(n);j>=0;){
    let l=m[++j%m.length];
    if(l==n)return;
    if(/*roving{*/eligible(l)/*}else{*/!p.contains(l.closest("[aria-disabled=true],[inert]"))&&l.checkVisibility({visibilityProperty:1})&&[...l.getClientRects()].some(r=>r.width*r.height)/*}roving*/){
        l.focus();
        if(l==document.activeElement)/*roving{*/{
            e.preventDefault();
            if(rules[p.role].press)l.click();
        }/*}else{*/e.preventDefault();/*}roving*/
        return
    }
}
}/*widgets{*/root.addEventListener("keydown",arrows);/*}else{*/);/*}widgets*/
