import{n as e}from"./rolldown-runtime-CRPlNszT.js";function t(e,t,n){let r=e.slice(0,t),i=e.slice(t);return`${!r||r.endsWith(`

`)?``:r.endsWith(`
`)?`
`:`

`}${n}${i?i.startsWith(`

`)?``:i.startsWith(`
`)?`
`:`

`:`
`}`}function n(e,n,r,i=m){let a=i.width.trim()||`\\linewidth`,o=i.placement.trim()||`t`,s=i.caption.trim()||m.caption,c=t(e,n,r.map((e,t)=>{let n=e.replace(/\\/g,`/`),r=i.label?.trim()||`fig:${(n.split(`/`).pop()??`figure`).replace(/\.[^.]+$/,``).replace(/-converted$/,``).toLowerCase().replace(/[^a-z0-9]+/g,`-`).replace(/^-|-$/g,``)||`figure`}`;return[`\\begin{figure}[${o}]`,`  \\centering`,`  \\includegraphics[width=${a}]{\\detokenize{${n}}}`,`  \\caption{${s}}`,`  \\label{${t>0?`${r}-${t+1}`:r}}`,`\\end{figure}`].join(`
`)}).join(`

`));return{text:c,cursorOffset:c.indexOf(s)+s.length}}function r(e,n,r,i){let s=r.map(e=>{let t=e.replace(/\\/g,`/`),n=t.split(`/`).pop()??`asset`,r=o(i,t);return S.has(n.split(`.`).pop()?.toLocaleLowerCase()??``)?`![${n.replace(/\.[^.]+$/,``).replace(/[-_]+/g,` `).trim()||`asset`}](<${r}>)`:`[${n}](<${r}>)`}),c=a(e,n,s);if(c)return c;let l=t(e,n,s.join(`

`));return{from:n,text:l,cursorOffset:l.length}}function i(e){let t=C.exec(e);if(!t||w.test(e))return null;let[n,r,i,a]=t,o=e.slice(n.length);if(o&&!a)return null;let s=o&&a.length<=4?a.length:1;return{indent:r+` `.repeat(i.length+s),empty:!o.replace(T,``).trim()}}function a(e,n,r){let a=[],o=0;for(let t of e.split(`
`))a.push({from:o,text:t}),o+=t.length+1;let s=a.length-1;for(;s>0&&a[s].from>n;)--s;for(let e=s;e>=0;--e){let t=a[e],n=i(t.text);if(n?.empty&&e===s){let e=(/[ \t]$/.test(t.text)?``:` `)+r.join(`

${n.indent}`);return{from:t.from+t.text.length,text:e,cursorOffset:e.length}}if(n){let t=e;for(;t+1<a.length&&!k(a[t+1].text);)t+=1;let i=r.map(e=>`

${n.indent}${e}`).join(``);return{from:a[t].from+a[t].text.length,text:i,cursorOffset:i.length}}if(k(t.text))break}let c=a[s].text,l=D(c);if(!c.trim()||!l)return null;for(let o=s-1;o>=0;--o){let s=a[o].text;if(!s.trim())continue;let c=i(s);if(c&&O(c.indent)<=O(l)){let i=t(e,n,r.map(e=>l+e).join(`

`));return{from:n,text:i,cursorOffset:i.length}}if(O(D(s))<O(l))return null}return null}function o(e,t){let n=e.replace(/\\/g,`/`).split(`/`).filter(Boolean),r=t.replace(/\\/g,`/`).split(`/`).filter(Boolean);for(n.pop();n.length&&r.length&&n[0]===r[0];)n.shift(),r.shift();return[...n.map(()=>`..`),...r].join(`/`)||`.`}function s(e,t){let n;try{n=decodeURIComponent(t).replace(/\\/g,`/`)}catch{return null}if(!n||n.startsWith(`/`)||v.test(n))return null;let r=e.replace(/\\/g,`/`).split(`/`).slice(0,-1).filter(Boolean);for(let e of n.split(`/`))if(e&&e!==`.`){if(e!==`..`)r.push(e);else if(!r.pop())return null}return r.join(`/`)||null}function c(e,t,n,r){let i=t.search(/[?#]/),a=i<0?t:t.slice(0,i),o=i<0?``:t.slice(i),c=s(e,a);if(!c)return null;if(n.has(c))return{path:c,suffix:o,extensionless:!1};if(!r||/\.[^/]+$/.test(c))return null;let l=[...n].filter(e=>b(e)===c);return l.length===1?{path:l[0],suffix:o,extensionless:!0}:null}function l(e,t,n,r,i=!1){let a=c(e,n,r,i);if(!a||i&&c(`root.tex`,n,r,!0))return null;let s=`${o(t,a.extensionless?b(a.path):a.path)}${a.suffix}`;return s===n?null:s}function u(e,t){let n=e.lastIndexOf(`
`,t-1)+1;for(let r=n;r<t;r+=1){if(e[r]!==`%`)continue;let t=0;for(let i=r-1;i>=n&&e[i]===`\\`;--i)t+=1;if(t%2==0)return!0}return!1}function d(e){let t=[];for(let n of e.matchAll(/<!--[\s\S]*?(?:-->|$)/g))t.push([n.index,n.index+n[0].length]);let n=null,r=0;for(;r<e.length;){let i=e.indexOf(`
`,r),a=i<0?e.length:i+1,o=e.slice(r,i<0?e.length:i),s=/^ {0,3}(`{3,}|~{3,})/.exec(o)?.[1];!n&&s?n={character:s[0],length:s.length,start:r}:n&&s?.[0]===n.character&&s.length>=n.length&&o.slice(o.indexOf(s)+s.length).trim()===``&&(t.push([n.start,a]),n=null),r=a}return n&&t.push([n.start,e.length]),e=>t.some(([t,n])=>e>=t&&e<n)}function f(e,t,n,r,i){return e.replace(t,(e,t,...a)=>{let o=a.slice(0,n.length).findIndex(e=>e!==void 0);if(o<0||r(a[n.length]))return e;let s=i(a[o]);return s?t+n[o](s):e})}function p(e,t,n,r){if(y(t)===y(n))return e;let i=e=>l(t,n,e,r);if(/\.md$/i.test(t)){let t=f(e,h,[e=>`<${e}>`,x],d(e),i);return f(t,g,[e=>`"${e}"`,e=>`'${e}'`,x],d(t),i)}return/\.tex$/i.test(t)?f(e,_,[e=>`\\detokenize{${e}}`,e=>e],t=>u(e,t),e=>l(t,n,e.trim(),r,!0)):e}var m,h,g,_,v,y,b,x,S,C,w,T,E,D,O,k;function A(){return(A=e((()=>{m={width:`\\linewidth`,placement:`t`,caption:`Describe the figure.`},h=/(!\[(?:\\.|[^\]\\\n])*\]\(\s*)(?:<([^>\n]*)>|((?:\\.|[^()\s])+))(?=(?:\s+(?:"(?:\\.|[^"\n])*"|'(?:\\.|[^'\n])*'|\((?:\\.|[^)\n])*\)))?\s*\))/g,g=/(<img\b[^>]*?\s+src\s*=\s*)(?:"([^"\n]*)"|'([^'\n]*)'|([^\s"'=<>`]+))/gi,_=/(\\includegraphics\*?(?:\s*\[[^\]\n]*\])?\s*\{)(?:\\detokenize\{([^{}]*)\}|([^{}]*))(?=\})/g,v=/^[a-z][a-z\d+.-]*:/i,y=e=>e.slice(0,Math.max(0,e.lastIndexOf(`/`))),b=e=>e.replace(/\.[^/.]+$/,``),x=e=>e.replaceAll(` `,`%20`),S=new Set([`png`,`jpg`,`jpeg`,`svg`,`webp`]),C=/^([ \t]*)([-+*]|\d{1,9}[.)])([ \t]*)/,w=/^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/,T=/^\[[ xX]\](?=[ \t]|$)/,E=/^[ \t]*(?:#{1,6}(?:[ \t]|$)|>|```|~~~)/,D=e=>/^[ \t]*/.exec(e)[0],O=e=>e.replace(/\t/g,`    `).length,k=e=>!e.trim()||E.test(e)||w.test(e)||i(e)!==null})))()}export{p as a,r as i,A as n,n as r,m as t};