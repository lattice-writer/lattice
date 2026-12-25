import{n as e}from"./rolldown-runtime-tkvu1Uhr.js";import{t}from"./escape-regexp-DUS2fU6n.js";import{c,f,h,i,m,p}from"./paper-source-DLhrB_30.js";import{a,i as l,n}from"./paper-notes-zh8NNlfp.js";function d(e){let t=e.page?`page=${e.page}&`:``;return`zotero://open-pdf/library/items/${encodeURIComponent(e.attachment)}?${t}annotation=${encodeURIComponent(e.key)}`}function r(e){return e.replace(/&(#x[\da-f]+|#\d+|[a-z]+);/gi,(e,t)=>{if(t[0]!==`#`)return _[t.toLowerCase()]??e;let c=t[1]===`x`||t[1]===`X`?Number.parseInt(t.slice(2),16):Number.parseInt(t.slice(1),10);return Number.isSafeInteger(c)&&c>0&&c<=1114111?String.fromCodePoint(c):e})}function s(e){let t=``;for(let f of e.split(/(<\/?[a-z]+(?:\s[^<>]*)?\/?>)/i)){let e=v.exec(f);if(!e){t+=c(r(f));continue}let h=e[2].toLowerCase();y[h]?t+=y[h]:(h===`br`||e[1]&&(h===`p`||h===`div`))&&(t+=`
`)}return t.split(`
`).map(e=>e.trim().replace(/^[#+-]/,`\\$&`).replace(/^(\d{1,9})([.)])/,`$1\\$2`)).join(`
`).replace(/\n{3,}/g,`

`).trim()}function o(e,t,i){let a=t.pageLabel||(t.page?String(t.page):``),l=a?i.page(a):``,n=t.page?f(e,t.page):null,r=t.text?m(t.text):null,o=[n&&l?r?p(l,n,r):`[${c(l)}](${n})`:c(l),`[Zotero](${d(t)})`].filter(Boolean).join(` · `),u=s(t.comment);if(t.text){let e=h(t.text,o);return u?`${e}

${u}`:e}return u?`${u} ${o}`:o}function u(e,f,h,i){let m=e??``,p=new Set,l=h.filter(e=>p.has(e.key)||function(e,c){return RegExp(`[?&]annotation=${t(encodeURIComponent(c))}(?![\\w%])`).test(e)}(m,e.key)?!1:(p.add(e.key),!0));if(!l.length)return{content:m,added:0};let n=l.map(e=>o(f,e,i)).join(`

`),d=/\(zotero:\/\/open-pdf\//i.test(m)?n:`## ${c(i.heading)}

${n}`;return{content:a(e,f,d),added:l.length}}async function g(e,t,c,f){let h=0;return{path:await l(e,t,e=>{let i=u(e,t,c,f);return(h=i.added)?i.content:null}),added:h}}var _,v,y;function b(){return(b=e((()=>{n(),i(),_={amp:`&`,lt:`<`,gt:`>`,quot:`"`,apos:`'`,nbsp:` `},v=/^<(\/?)(b|strong|i|em|sub|sup|span|br|p|div)(?:\s[^<>]*)?\/?>$/i,y={b:`**`,strong:`**`,i:`*`,em:`*`}})))()}b();export{g as addZoteroAnnotations,u as withZoteroAnnotations,d as zoteroAnnotationHref,o as zoteroAnnotationMarkdown,s as zoteroCommentMarkdown};