import{n as e}from"./rolldown-runtime-tkvu1Uhr.js";function t(e,t,n){let r=e.slice(0,t),i=e.slice(t);return`${!r||r.endsWith(`

`)?``:r.endsWith(`
`)?`
`:`

`}${n}${i?i.startsWith(`

`)?``:i.startsWith(`
`)?`
`:`

`:`
`}`}function n(e,n,r,i=d){let a=i.width.trim()||`\\linewidth`,o=i.placement.trim()||`t`,s=i.caption.trim()||d.caption,c=t(e,n,r.map((e,t)=>{let n=e.replace(/\\/g,`/`),r=i.label?.trim()||`fig:${(n.split(`/`).pop()??`figure`).replace(/\.[^.]+$/,``).replace(/-converted$/,``).toLowerCase().replace(/[^a-z0-9]+/g,`-`).replace(/^-|-$/g,``)||`figure`}`;return[`\\begin{figure}[${o}]`,`  \\centering`,`  \\includegraphics[width=${a}]{\\detokenize{${n}}}`,`  \\caption{${s}}`,`  \\label{${t>0?`${r}-${t+1}`:r}}`,`\\end{figure}`].join(`
`)}).join(`

`));return{text:c,cursorOffset:c.indexOf(s)+s.length}}function r(e,n,r,o){let s=r.map(e=>{let t=e.replace(/\\/g,`/`),n=t.split(`/`).pop()??`asset`,r=a(o,t);return y.has(n.split(`.`).pop()?.toLocaleLowerCase()??``)?`![${n.replace(/\.[^.]+$/,``).replace(/[-_]+/g,` `).trim()||`asset`}](<${r}>)`:`[${n}](<${r}>)`}),c=function(e,n,r){let a=[],o=0;for(let t of e.split(`
`))a.push({from:o,text:t}),o+=t.length+1;let s=a.length-1;for(;s>0&&a[s].from>n;)--s;for(let e=s;e>=0;--e){let t=a[e],n=i(t.text);if(n?.empty&&e===s){let e=(/[ \t]$/.test(t.text)?``:` `)+r.join(`

${n.indent}`);return{from:t.from+t.text.length,text:e,cursorOffset:e.length}}if(n){let t=e;for(;t+1<a.length&&!E(a[t+1].text);)t+=1;let i=r.map(e=>`

${n.indent}${e}`).join(``);return{from:a[t].from+a[t].text.length,text:i,cursorOffset:i.length}}if(E(t.text))break}let c=a[s].text,l=w(c);if(!c.trim()||!l)return null;for(let o=s-1;o>=0;--o){let s=a[o].text;if(!s.trim())continue;let c=i(s);if(c&&T(c.indent)<=T(l)){let i=t(e,n,r.map(e=>l+e).join(`

`));return{from:n,text:i,cursorOffset:i.length}}if(T(w(s))<T(l))return null}return null}(e,n,s);if(c)return c;let l=t(e,n,s.join(`

`));return{from:n,text:l,cursorOffset:l.length}}function i(e){let t=b.exec(e);if(!t||x.test(e))return null;let[n,r,i,a]=t,o=e.slice(n.length);if(o&&!a)return null;let s=o&&a.length<=4?a.length:1;return{indent:r+` `.repeat(i.length+s),empty:!o.replace(S,``).trim()}}function a(e,t){let n=e.replace(/\\/g,`/`).split(`/`).filter(Boolean),r=t.replace(/\\/g,`/`).split(`/`).filter(Boolean);for(n.pop();n.length&&r.length&&n[0]===r[0];)n.shift(),r.shift();return[...n.map(()=>`..`),...r].join(`/`)||`.`}function o(e,t,n,r){let i=t.search(/[?#]/),a=i<0?t:t.slice(0,i),o=i<0?``:t.slice(i),s=function(e,t){let n;try{n=decodeURIComponent(t).replace(/\\/g,`/`)}catch{return null}if(!n||n.startsWith(`/`)||h.test(n))return null;let r=e.replace(/\\/g,`/`).split(`/`).slice(0,-1).filter(Boolean);for(let e of n.split(`/`))if(e&&e!==`.`){if(e!==`..`)r.push(e);else if(!r.pop())return null}return r.join(`/`)||null}(e,a);if(!s)return null;if(n.has(s))return{path:s,suffix:o,extensionless:!1};if(!r||/\.[^/]+$/.test(s))return null;let c=[...n].filter(e=>_(e)===s);return c.length===1?{path:c[0],suffix:o,extensionless:!0}:null}function s(e,t,n,r,i=!1){let s=o(e,n,r,i);if(!s||i&&o(`root.tex`,n,r,!0))return null;let c=`${a(t,s.extensionless?_(s.path):s.path)}${s.suffix}`;return c===n?null:c}function c(e){let t=[];for(let n of e.matchAll(/<!--[\s\S]*?(?:-->|$)/g))t.push([n.index,n.index+n[0].length]);let n=null,r=0;for(;r<e.length;){let i=e.indexOf(`
`,r),a=i<0?e.length:i+1,o=e.slice(r,i<0?e.length:i),s=/^ {0,3}(`{3,}|~{3,})/.exec(o)?.[1];!n&&s?n={character:s[0],length:s.length,start:r}:n&&s?.[0]===n.character&&s.length>=n.length&&o.slice(o.indexOf(s)+s.length).trim()===``&&(t.push([n.start,a]),n=null),r=a}return n&&t.push([n.start,e.length]),e=>t.some(([t,n])=>e>=t&&e<n)}function l(e,t,n,r,i){return e.replace(t,(e,t,...a)=>{let o=a.slice(0,n.length).findIndex(e=>e!==void 0);if(o<0||r(a[n.length]))return e;let s=i(a[o]);return s?t+n[o](s):e})}function u(e,t,n,r){if(g(t)===g(n))return e;let i=e=>s(t,n,e,r);if(/\.md$/i.test(t)){let t=l(e,f,[e=>`<${e}>`,v],c(e),i);return l(t,p,[e=>`"${e}"`,e=>`'${e}'`,v],c(t),i)}return/\.tex$/i.test(t)?l(e,m,[e=>`\\detokenize{${e}}`,e=>e],t=>function(e,t){let n=e.lastIndexOf(`
`,t-1)+1;for(let r=n;r<t;r+=1){if(e[r]!==`%`)continue;let t=0;for(let i=r-1;i>=n&&e[i]===`\\`;--i)t+=1;if(t%2==0)return!0}return!1}(e,t),e=>s(t,n,e.trim(),r,!0)):e}var d,f,p,m,h,g,_,v,y,b,x,S,C,w,T,E;function D(){return(D=e((()=>{d={width:`\\linewidth`,placement:`t`,caption:`Describe the figure.`},f=/(!\[(?:\\.|[^\]\\\n])*\]\(\s*)(?:<([^>\n]*)>|((?:\\.|[^()\s])+))(?=(?:\s+(?:"(?:\\.|[^"\n])*"|'(?:\\.|[^'\n])*'|\((?:\\.|[^)\n])*\)))?\s*\))/g,p=/(<img\b[^>]*?\s+src\s*=\s*)(?:"([^"\n]*)"|'([^'\n]*)'|([^\s"'=<>`]+))/gi,m=/(\\includegraphics\*?(?:\s*\[[^\]\n]*\])?\s*\{)(?:\\detokenize\{([^{}]*)\}|([^{}]*))(?=\})/g,h=/^[a-z][a-z\d+.-]*:/i,g=e=>e.slice(0,Math.max(0,e.lastIndexOf(`/`))),_=e=>e.replace(/\.[^/.]+$/,``),v=e=>e.replaceAll(` `,`%20`),y=new Set([`png`,`jpg`,`jpeg`,`svg`,`webp`]),b=/^([ \t]*)([-+*]|\d{1,9}[.)])([ \t]*)/,x=/^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/,S=/^\[[ xX]\](?=[ \t]|$)/,C=/^[ \t]*(?:#{1,6}(?:[ \t]|$)|>|```|~~~)/,w=e=>/^[ \t]*/.exec(e)[0],T=e=>e.replace(/\t/g,`    `).length,E=e=>!e.trim()||C.test(e)||x.test(e)||i(e)!==null})))()}export{u as a,r as i,D as n,n as r,d as t};