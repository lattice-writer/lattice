import{n}from"./rolldown-runtime-tkvu1Uhr.js";import{a,i}from"./core-Bl7bsb1O.js";import{c,i as e}from"./paper-source-DLhrB_30.js";import{l,r}from"./project-files-changed-BbnkB-p0.js";import{r as s}from"./paper-link-Cf5cia7r.js";function o(n){return`notes/${(n.citationKey?.trim()||n.arxivId).replace(/[^\p{L}\p{N}._-]+/gu,`-`).replace(/^[-.]+|-+$/g,``)||`paper`}.md`}function t(n,a,i){if(n===null){let n=c(a.title.trim()||a.arxivId);return`# ${n}

[${n}](${s(o(a),a)})

${i}
`}let e=n.trimEnd();return e?`${e}

${i}
`:`${i}
`}async function u(n,i,c){let e=o(i),{exists:r}=await a(`stat_project_file`,{path:e}),s=r?await a(`read_project_file`,{path:e,projectRoot:n}):null,t=c(s);return t===null||(await a(`write_project_file`,{path:e,projectRoot:n,content:t,...s===null?{}:{baseContent:s}}),r||l()),e}function d(n,a,i){return u(n,a,n=>t(n,a,i))}function f(){return(f=n((()=>{i(),r(),e()})))()}export{t as a,u as i,f as n,o as r,d as t};