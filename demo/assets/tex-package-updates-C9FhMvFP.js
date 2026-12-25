import{n}from"./rolldown-runtime-tkvu1Uhr.js";import{t}from"./dist-CMNVtHAh.js";import{n as e,t as r}from"./host-error-text-ue44fz1f.js";import{a}from"./i18n-CrSUGVcV.js";function i(n){let[e=``,...a]=n.split(`
`),i=s.get(e);if(i)return{summary:t._(i),detail:a.join(`
`).trim()};let[o=``,...c]=r(n).split(`
`);return{summary:o,detail:c.join(`
`).trim()}}var o,s;function c(){return(c=n((()=>{a(),e(),o=`sudo tlmgr update --self --all`,s=new Map([[`Administrator approval was cancelled, so nothing was updated.`,{id:`ciy0mO`}],[`TeX Live's package manager could not update the packages.`,{id:`eHeGly`}],[`BasicTeX is installed, but its LaTeX packages could not be updated. Update them later from Settings → TeX doctor.`,{id:`1ReCjr`}]])})))()}export{c as n,i as r,o as t};