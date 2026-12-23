import{n as e}from"./rolldown-runtime-CRPlNszT.js";import{a as t,i as n}from"./core-BGYWXCsK.js";import{c as r,i}from"./paper-source-ZgT9p79w.js";import{l as a,r as o}from"./project-files-changed-D1g6tVLn.js";import{r as s}from"./paper-link-BBHaN1aU.js";function c(e){return`notes/${(e.citationKey?.trim()||e.arxivId).replace(/[^\p{L}\p{N}._-]+/gu,`-`).replace(/^[-.]+|-+$/g,``)||`paper`}.md`}function l(e,t,n){if(e===null){let e=r(t.title.trim()||t.arxivId);return`# ${e}

[${e}](${s(c(t),t)})

${n}
`}let i=e.trimEnd();return i?`${i}

${n}
`:`${n}
`}async function u(e,n,r){let i=c(n),{exists:o}=await t(`stat_project_file`,{path:i}),s=o?await t(`read_project_file`,{path:i,projectRoot:e}):null,l=r(s);return l===null||(await t(`write_project_file`,{path:i,projectRoot:e,content:l,...s===null?{}:{baseContent:s}}),o||a()),i}function d(e,t,n){return u(e,t,e=>l(e,t,n))}function f(){return(f=e((()=>{n(),o(),i()})))()}export{l as a,u as i,f as n,c as r,d as t};