import{n as e}from"./rolldown-runtime-CRPlNszT.js";import{n as t,r as n}from"./project-DXplBGGj.js";var r;function i(){return(i=e((()=>{r=`<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Attention laboratory</title>
  <style>
    :root {
      color-scheme: light dark;
      font-family: Inter, ui-sans-serif, system-ui, sans-serif;
      background: #eeece6;
      color: #23221f;
      --accent: #6757d9;
      --accent-soft: color-mix(in srgb, var(--accent) 12%, Canvas);
      --line: color-mix(in srgb, CanvasText 12%, Canvas);
      --muted: color-mix(in srgb, CanvasText 64%, transparent);
      --panel: color-mix(in srgb, Canvas 96%, transparent);
    }
    * { box-sizing: border-box; }
    body { margin: 0; min-height: 100vh; background: radial-gradient(circle at 15% 0%, #d9d3ff 0, transparent 30%), #eeece6; }
    button, input { font: inherit; }
    button { color: inherit; }
    .shell { width: min(1120px, calc(100% - 32px)); margin: 0 auto; padding: 48px 0 64px; }
    header { max-width: 760px; margin-bottom: 28px; }
    .eyebrow { margin: 0 0 10px; color: var(--accent); font-size: 12px; font-weight: 750; letter-spacing: .1em; text-transform: uppercase; }
    h1 { margin: 0; font-size: clamp(32px, 5vw, 56px); line-height: 1.02; letter-spacing: -.045em; }
    h2 { margin: 0; font-size: 18px; letter-spacing: -.015em; }
    h3 { margin: 0 0 8px; font-size: 14px; }
    p { color: var(--muted); line-height: 1.65; }
    .lede { max-width: 680px; font-size: 17px; }
    .grid { display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(280px, .75fr); gap: 16px; align-items: start; }
    .panel { border: 1px solid var(--line); border-radius: 18px; background: var(--panel); box-shadow: 0 18px 50px rgb(40 37 25 / .08); }
    .workspace { padding: 24px; }
    .side { display: grid; gap: 16px; }
    .side .panel { padding: 20px; }
    .control-label { display: block; margin: 22px 0 10px; color: var(--muted); font-size: 12px; font-weight: 700; text-transform: uppercase; letter-spacing: .06em; }
    .tokens, .heads { display: flex; flex-wrap: wrap; gap: 8px; }
    .token, .head { min-height: 40px; border: 1px solid var(--line); border-radius: 10px; padding: 8px 12px; background: Canvas; cursor: pointer; }
    .token:hover, .head:hover, button:focus-visible { border-color: color-mix(in srgb, var(--accent) 50%, var(--line)); background: var(--accent-soft); }
    button:focus-visible, input:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
    button[aria-pressed="true"] { border-color: transparent; background: var(--accent); color: white; }
    .equation { margin: 22px 0; padding: 16px; border-radius: 12px; background: color-mix(in srgb, CanvasText 4%, Canvas); overflow-x: auto; text-align: center; font: 17px Georgia, serif; }
    .temperature-row { display: grid; grid-template-columns: auto 1fr 48px; gap: 12px; align-items: center; margin-bottom: 22px; }
    input[type="range"] { width: 100%; accent-color: var(--accent); }
    output { font-variant-numeric: tabular-nums; }
    .matrix-wrap { overflow-x: auto; }
    .matrix { width: 100%; border-collapse: separate; border-spacing: 6px; font-size: 13px; }
    .matrix th { padding: 6px; color: var(--muted); font-weight: 600; }
    .matrix th:first-child { text-align: right; }
    .matrix td { min-width: 60px; height: 54px; border-radius: 8px; text-align: center; font-variant-numeric: tabular-nums; transition: background 160ms ease-out, color 160ms ease-out, transform 160ms ease-out; }
    .matrix tr.active td { transform: translateY(-1px); }
    .matrix tr.active th { color: var(--accent); }
    .bars { display: grid; gap: 10px; margin-top: 20px; }
    .bar { display: grid; grid-template-columns: 78px 1fr 44px; gap: 10px; align-items: center; font-size: 13px; }
    .track { height: 9px; overflow: hidden; border-radius: 99px; background: color-mix(in srgb, CanvasText 9%, Canvas); }
    .fill { height: 100%; border-radius: inherit; background: var(--accent); transition: width 180ms ease-out; }
    .metric { display: grid; grid-template-columns: 1fr auto; gap: 6px; margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--line); font-size: 13px; }
    .metric span { color: var(--muted); }
    .steps { margin: 14px 0 0; padding: 0; list-style: none; counter-reset: steps; }
    .steps li { counter-increment: steps; display: grid; grid-template-columns: 26px 1fr; gap: 10px; padding: 10px 0; border-top: 1px solid var(--line); color: var(--muted); font-size: 13px; line-height: 1.5; }
    .steps li::before { content: counter(steps); display: grid; place-items: center; width: 22px; height: 22px; border-radius: 50%; background: var(--accent-soft); color: var(--accent); font-weight: 750; }
    .callout { border-left: 3px solid var(--accent); padding-left: 14px; }
    .callout strong { display: block; margin-bottom: 4px; }
    footer { margin-top: 18px; color: var(--muted); font-size: 12px; }
    @media (max-width: 820px) { .grid { grid-template-columns: 1fr; } .shell { padding-top: 28px; } }
    @media (max-width: 520px) { .shell { width: min(100% - 20px, 1120px); } .workspace { padding: 16px; } .matrix td { min-width: 48px; } }
    @media (prefers-reduced-motion: reduce) { .matrix td, .fill { transition: none; } }
  </style>
</head>
<body>
  <div class="shell">
    <header>
      <p class="eyebrow">Lattice interactive research note</p>
      <h1>Attention laboratory</h1>
      <p class="lede">Choose a head, query token, and temperature to follow scaled dot-product attention from raw compatibility scores to a weighted context vector.</p>
    </header>

    <div class="grid">
      <main class="panel workspace">
        <h2>Interactive attention matrix</h2>
        <p>The values are a designed teaching example, not measurements from a trained model. Every row represents one query and every column represents one key.</p>

        <span class="control-label">Illustrative head</span>
        <div class="heads" role="group" aria-label="Attention head">
          <button class="head" type="button" aria-pressed="true" data-head="0">Head 1 · local</button>
          <button class="head" type="button" aria-pressed="false" data-head="1">Head 2 · relation</button>
          <button class="head" type="button" aria-pressed="false" data-head="2">Head 3 · global</button>
        </div>

        <span class="control-label">Query token</span>
        <div class="tokens" role="group" aria-label="Query token"></div>

        <div class="equation" aria-label="Scaled dot-product attention equation">
          Attention(Q, K, V) = softmax(QK<sup>T</sup> / √d<sub>k</sub>)V
        </div>

        <label class="temperature-row">
          <span>Temperature</span>
          <input id="temperature" type="range" min="0.35" max="2" value="1" step="0.05">
          <output id="temperature-value" for="temperature">1.00</output>
        </label>

        <div class="matrix-wrap">
          <table class="matrix" aria-label="Attention weights">
            <thead><tr id="matrix-head"><th scope="col">Q \\ K</th></tr></thead>
            <tbody id="matrix-body"></tbody>
          </table>
        </div>

        <div class="bars" id="bars" aria-live="polite"></div>
      </main>

      <aside class="side">
        <section class="panel">
          <h2>Read the selected row</h2>
          <p id="selection-copy"></p>
          <div class="metric"><span>Largest weight</span><output id="largest"></output></div>
          <div class="metric"><span>Entropy</span><output id="entropy"></output></div>
          <div class="metric"><span>Weight sum</span><output id="weight-sum"></output></div>
        </section>

        <section class="panel">
          <h2>Computation</h2>
          <ol class="steps">
            <li>Project token representations into query, key, and value spaces.</li>
            <li>Compare one query with every visible key using dot products.</li>
            <li>Scale the scores, then normalize them with softmax.</li>
            <li>Use the resulting weights to mix the value vectors.</li>
          </ol>
        </section>

        <section class="panel callout">
          <strong>A visualization is not a causal explanation.</strong>
          <span>The matrix shows routing weights in one operation. Residual streams, value vectors, later layers, and the task objective also shape the final prediction.</span>
        </section>
      </aside>
    </div>

    <footer>Edit this file to change the sentence, scores, colors, or explanatory copy. Lattice previews the result without leaving the research project.</footer>
  </div>

  <script>
    const tokens = ["attention", "connects", "every", "position"];
    const scoreSets = [
      [
        [1.5, 0.7, 0.1, -0.2],
        [0.4, 1.2, 0.1, 0.8],
        [-0.1, 0.3, 1.4, 0.9],
        [-0.2, 0.5, 0.8, 1.3]
      ],
      [
        [0.8, 1.5, 0.0, 0.4],
        [1.4, 0.5, 0.2, 1.0],
        [0.3, 0.9, 0.5, 1.4],
        [0.7, 1.3, 0.4, 0.6]
      ],
      [
        [0.9, 0.8, 0.7, 1.0],
        [0.8, 0.9, 0.8, 1.0],
        [0.7, 0.8, 0.9, 1.0],
        [0.8, 0.8, 0.8, 0.9]
      ]
    ];
    const headNames = ["local", "relation", "global"];
    const tokenRoot = document.querySelector(".tokens");
    const matrixHead = document.querySelector("#matrix-head");
    const matrixBody = document.querySelector("#matrix-body");
    const bars = document.querySelector("#bars");
    const temperature = document.querySelector("#temperature");
    let selectedHead = 0;
    let selectedQuery = 1;

    tokenRoot.innerHTML = tokens.map((token, index) =>
      \`<button class="token" type="button" data-query="\${index}" aria-pressed="\${index === selectedQuery}">\${token}</button>\`
    ).join("");
    matrixHead.insertAdjacentHTML("beforeend", tokens.map(token => \`<th scope="col">\${token}</th>\`).join(""));

    function softmax(scores, value) {
      const scaled = scores.map(score => score / value);
      const max = Math.max(...scaled);
      const exponents = scaled.map(score => Math.exp(score - max));
      const total = exponents.reduce((sum, item) => sum + item, 0);
      return exponents.map(item => item / total);
    }

    function color(weight, active) {
      const alpha = 0.08 + weight * 0.82;
      return active
        ? \`color-mix(in srgb, var(--accent) \${Math.round(alpha * 100)}%, Canvas)\`
        : \`color-mix(in srgb, var(--accent) \${Math.round(alpha * 55)}%, Canvas)\`;
    }

    function render() {
      const temp = Number(temperature.value);
      const weights = scoreSets[selectedHead].map(row => softmax(row, temp));
      document.querySelector("#temperature-value").value = temp.toFixed(2);
      document.querySelectorAll(".head").forEach((button, index) => button.setAttribute("aria-pressed", String(index === selectedHead)));
      document.querySelectorAll(".token").forEach((button, index) => button.setAttribute("aria-pressed", String(index === selectedQuery)));

      matrixBody.innerHTML = weights.map((row, rowIndex) => \`
        <tr class="\${rowIndex === selectedQuery ? "active" : ""}">
          <th scope="row">\${tokens[rowIndex]}</th>
          \${row.map(weight => \`<td style="background:\${color(weight, rowIndex === selectedQuery)}">\${weight.toFixed(2)}</td>\`).join("")}
        </tr>\`).join("");

      const selected = weights[selectedQuery];
      bars.innerHTML = selected.map((weight, index) => \`
        <div class="bar">
          <span>\${tokens[index]}</span>
          <div class="track"><div class="fill" style="width:\${weight * 100}%"></div></div>
          <output>\${weight.toFixed(2)}</output>
        </div>\`).join("");

      const largestIndex = selected.indexOf(Math.max(...selected));
      const entropy = -selected.reduce((sum, weight) => sum + weight * Math.log2(weight), 0);
      document.querySelector("#selection-copy").textContent = \`In the \${headNames[selectedHead]} head, “\${tokens[selectedQuery]}” assigns its largest weight to “\${tokens[largestIndex]}”. Raise temperature to flatten the row; lower it to concentrate the distribution.\`;
      document.querySelector("#largest").value = \`\${tokens[largestIndex]} · \${selected[largestIndex].toFixed(2)}\`;
      document.querySelector("#entropy").value = \`\${entropy.toFixed(2)} bits\`;
      document.querySelector("#weight-sum").value = selected.reduce((sum, weight) => sum + weight, 0).toFixed(4);
    }

    document.querySelectorAll(".head").forEach(button => button.addEventListener("click", () => {
      selectedHead = Number(button.dataset.head);
      render();
    }));
    document.querySelectorAll(".token").forEach(button => button.addEventListener("click", () => {
      selectedQuery = Number(button.dataset.query);
      render();
    }));
    temperature.addEventListener("input", render);
    render();
  <\/script>
</body>
</html>
`})))()}var a;function o(){return(o=e((()=>{a=`{
  "type": "excalidraw",
  "version": 2,
  "source": "lattice",
  "elements": [
    {
      "id": "title",
      "type": "text",
      "x": 70.0,
      "y": 48.0,
      "width": 878.76,
      "height": 45.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a0",
      "roundness": null,
      "seed": 409318665,
      "version": 1,
      "versionNonce": 339142609,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "How scaled dot-product attention moves information",
      "fontSize": 36.0,
      "fontFamily": 6,
      "textAlign": "left",
      "verticalAlign": "top",
      "containerId": null,
      "originalText": "How scaled dot-product attention moves information",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "subtitle",
      "type": "text",
      "x": 72.0,
      "y": 96.0,
      "width": 486.0,
      "height": 25.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a1",
      "roundness": null,
      "seed": 291241145,
      "version": 1,
      "versionNonce": 1824939649,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Each box and arrow remains editable in the canvas.",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "left",
      "verticalAlign": "top",
      "containerId": null,
      "originalText": "Each box and arrow remains editable in the canvas.",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "query",
      "type": "rectangle",
      "x": 80.0,
      "y": 185.0,
      "width": 210.0,
      "height": 105.0,
      "angle": 0.0,
      "strokeColor": "#1971c2",
      "backgroundColor": "#ffffff",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a2",
      "roundness": null,
      "seed": 2026796515,
      "version": 1,
      "versionNonce": 432559679,
      "isDeleted": false,
      "boundElements": [
        {
          "id": "query-label",
          "type": "text"
        }
      ],
      "updated": 1,
      "link": null,
      "locked": false
    },
    {
      "id": "query-label",
      "type": "text",
      "x": 103.6,
      "y": 200.0,
      "width": 162.8,
      "height": 75.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a3",
      "roundness": null,
      "seed": 1548514800,
      "version": 1,
      "versionNonce": 1823036356,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Query\\nWhat am I looking\\nfor?",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "center",
      "verticalAlign": "middle",
      "containerId": "query",
      "originalText": "Query\\nWhat am I looking for?",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "key",
      "type": "rectangle",
      "x": 80.0,
      "y": 345.0,
      "width": 210.0,
      "height": 105.0,
      "angle": 0.0,
      "strokeColor": "#6741d9",
      "backgroundColor": "#ffffff",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a4",
      "roundness": null,
      "seed": 1746258028,
      "version": 1,
      "versionNonce": 1584853616,
      "isDeleted": false,
      "boundElements": [
        {
          "id": "key-label",
          "type": "text"
        }
      ],
      "updated": 1,
      "link": null,
      "locked": false
    },
    {
      "id": "key-label",
      "type": "text",
      "x": 101.1,
      "y": 372.5,
      "width": 167.8,
      "height": 50.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a5",
      "roundness": null,
      "seed": 1749317211,
      "version": 1,
      "versionNonce": 1353822663,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Key\\nWhat do I contain?",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "center",
      "verticalAlign": "middle",
      "containerId": "key",
      "originalText": "Key\\nWhat do I contain?",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "value",
      "type": "rectangle",
      "x": 80.0,
      "y": 545.0,
      "width": 210.0,
      "height": 105.0,
      "angle": 0.0,
      "strokeColor": "#2f9e44",
      "backgroundColor": "#ffffff",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a6",
      "roundness": null,
      "seed": 1113510858,
      "version": 1,
      "versionNonce": 1922201178,
      "isDeleted": false,
      "boundElements": [
        {
          "id": "value-label",
          "type": "text"
        }
      ],
      "updated": 1,
      "link": null,
      "locked": false
    },
    {
      "id": "value-label",
      "type": "text",
      "x": 86.6,
      "y": 560.0,
      "width": 196.8,
      "height": 75.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a7",
      "roundness": null,
      "seed": 869775965,
      "version": 1,
      "versionNonce": 1629448629,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Value\\nWhat information do I\\ncarry?",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "center",
      "verticalAlign": "middle",
      "containerId": "value",
      "originalText": "Value\\nWhat information do I carry?",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "scores",
      "type": "rectangle",
      "x": 390.0,
      "y": 260.0,
      "width": 220.0,
      "height": 120.0,
      "angle": 0.0,
      "strokeColor": "#6741d9",
      "backgroundColor": "#ffffff",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a8",
      "roundness": null,
      "seed": 1189157394,
      "version": 1,
      "versionNonce": 1396922354,
      "isDeleted": false,
      "boundElements": [
        {
          "id": "scores-label",
          "type": "text"
        }
      ],
      "updated": 1,
      "link": null,
      "locked": false
    },
    {
      "id": "scores-label",
      "type": "text",
      "x": 417.6,
      "y": 295.0,
      "width": 164.8,
      "height": 50.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "a9",
      "roundness": null,
      "seed": 350174165,
      "version": 1,
      "versionNonce": 861678685,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Similarity scores\\nQKᵀ / √dₖ",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "center",
      "verticalAlign": "middle",
      "containerId": "scores",
      "originalText": "Similarity scores\\nQKᵀ / √dₖ",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "softmax",
      "type": "rectangle",
      "x": 710.0,
      "y": 260.0,
      "width": 220.0,
      "height": 120.0,
      "angle": 0.0,
      "strokeColor": "#e8590c",
      "backgroundColor": "#ffffff",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aA",
      "roundness": null,
      "seed": 524283721,
      "version": 1,
      "versionNonce": 1951223697,
      "isDeleted": false,
      "boundElements": [
        {
          "id": "softmax-label",
          "type": "text"
        }
      ],
      "updated": 1,
      "link": null,
      "locked": false
    },
    {
      "id": "softmax-label",
      "type": "text",
      "x": 751.6,
      "y": 282.5,
      "width": 136.8,
      "height": 75.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aB",
      "roundness": null,
      "seed": 294516442,
      "version": 1,
      "versionNonce": 713613226,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Softmax\\nNormalize into\\nweights",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "center",
      "verticalAlign": "middle",
      "containerId": "softmax",
      "originalText": "Softmax\\nNormalize into weights",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "weighted",
      "type": "rectangle",
      "x": 1010.0,
      "y": 400.0,
      "width": 230.0,
      "height": 120.0,
      "angle": 0.0,
      "strokeColor": "#f08c00",
      "backgroundColor": "#ffffff",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aC",
      "roundness": null,
      "seed": 1598932880,
      "version": 1,
      "versionNonce": 522424292,
      "isDeleted": false,
      "boundElements": [
        {
          "id": "weighted-label",
          "type": "text"
        }
      ],
      "updated": 1,
      "link": null,
      "locked": false
    },
    {
      "id": "weighted-label",
      "type": "text",
      "x": 1027.4,
      "y": 435.0,
      "width": 195.2,
      "height": 50.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aD",
      "roundness": null,
      "seed": 1514052991,
      "version": 1,
      "versionNonce": 1162520523,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Weighted sum\\nAttention weights × V",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "center",
      "verticalAlign": "middle",
      "containerId": "weighted",
      "originalText": "Weighted sum\\nAttention weights × V",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "context",
      "type": "rectangle",
      "x": 1350.0,
      "y": 400.0,
      "width": 230.0,
      "height": 120.0,
      "angle": 0.0,
      "strokeColor": "#2f9e44",
      "backgroundColor": "#ffffff",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aE",
      "roundness": null,
      "seed": 210178172,
      "version": 1,
      "versionNonce": 324456384,
      "isDeleted": false,
      "boundElements": [
        {
          "id": "context-label",
          "type": "text"
        }
      ],
      "updated": 1,
      "link": null,
      "locked": false
    },
    {
      "id": "context-label",
      "type": "text",
      "x": 1369.9,
      "y": 422.5,
      "width": 190.2,
      "height": 75.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aF",
      "roundness": null,
      "seed": 1860268139,
      "version": 1,
      "versionNonce": 1797628887,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Context vectors\\nInformation for each\\ntoken",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "center",
      "verticalAlign": "middle",
      "containerId": "context",
      "originalText": "Context vectors\\nInformation for each token",
      "autoResize": true,
      "lineHeight": 1.25
    },
    {
      "id": "q-to-scores",
      "type": "arrow",
      "x": 290.0,
      "y": 237.0,
      "width": 100.0,
      "height": 63.0,
      "angle": 0.0,
      "strokeColor": "#1971c2",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aG",
      "roundness": null,
      "seed": 1829976982,
      "version": 1,
      "versionNonce": 926570646,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "points": [
        [
          0.0,
          0.0
        ],
        [
          100.0,
          63.0
        ]
      ],
      "lastCommittedPoint": null,
      "startBinding": null,
      "endBinding": null,
      "startArrowhead": null,
      "endArrowhead": "arrow",
      "elbowed": false
    },
    {
      "id": "k-to-scores",
      "type": "arrow",
      "x": 290.0,
      "y": 397.0,
      "width": 100.0,
      "height": 77.0,
      "angle": 0.0,
      "strokeColor": "#6741d9",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aH",
      "roundness": null,
      "seed": 811066524,
      "version": 1,
      "versionNonce": 990935648,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "points": [
        [
          0.0,
          0.0
        ],
        [
          100.0,
          -77.0
        ]
      ],
      "lastCommittedPoint": null,
      "startBinding": null,
      "endBinding": null,
      "startArrowhead": null,
      "endArrowhead": "arrow",
      "elbowed": false
    },
    {
      "id": "scores-to-softmax",
      "type": "arrow",
      "x": 610.0,
      "y": 320.0,
      "width": 100.0,
      "height": 0.0,
      "angle": 0.0,
      "strokeColor": "#6741d9",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aI",
      "roundness": null,
      "seed": 2028640951,
      "version": 1,
      "versionNonce": 843680883,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "points": [
        [
          0.0,
          0.0
        ],
        [
          100.0,
          0.0
        ]
      ],
      "lastCommittedPoint": null,
      "startBinding": null,
      "endBinding": null,
      "startArrowhead": null,
      "endArrowhead": "arrow",
      "elbowed": false
    },
    {
      "id": "softmax-to-weighted",
      "type": "arrow",
      "x": 930.0,
      "y": 320.0,
      "width": 80.0,
      "height": 120.0,
      "angle": 0.0,
      "strokeColor": "#e8590c",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aJ",
      "roundness": null,
      "seed": 1860222233,
      "version": 1,
      "versionNonce": 1892585441,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "points": [
        [
          0.0,
          0.0
        ],
        [
          80.0,
          120.0
        ]
      ],
      "lastCommittedPoint": null,
      "startBinding": null,
      "endBinding": null,
      "startArrowhead": null,
      "endArrowhead": "arrow",
      "elbowed": false
    },
    {
      "id": "value-to-weighted",
      "type": "arrow",
      "x": 290.0,
      "y": 597.0,
      "width": 720.0,
      "height": 137.0,
      "angle": 0.0,
      "strokeColor": "#2f9e44",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aK",
      "roundness": null,
      "seed": 467817318,
      "version": 1,
      "versionNonce": 169888294,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "points": [
        [
          0.0,
          0.0
        ],
        [
          720.0,
          -137.0
        ]
      ],
      "lastCommittedPoint": null,
      "startBinding": null,
      "endBinding": null,
      "startArrowhead": null,
      "endArrowhead": "arrow",
      "elbowed": false
    },
    {
      "id": "weighted-to-context",
      "type": "arrow",
      "x": 1240.0,
      "y": 460.0,
      "width": 110.0,
      "height": 0.0,
      "angle": 0.0,
      "strokeColor": "#2f9e44",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aL",
      "roundness": null,
      "seed": 2091096484,
      "version": 1,
      "versionNonce": 187186104,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "points": [
        [
          0.0,
          0.0
        ],
        [
          110.0,
          0.0
        ]
      ],
      "lastCommittedPoint": null,
      "startBinding": null,
      "endBinding": null,
      "startArrowhead": null,
      "endArrowhead": "arrow",
      "elbowed": false
    },
    {
      "id": "hint",
      "type": "text",
      "x": 390.0,
      "y": 610.0,
      "width": 610.2,
      "height": 25.0,
      "angle": 0.0,
      "strokeColor": "#1e1e1e",
      "backgroundColor": "transparent",
      "fillStyle": "solid",
      "strokeWidth": 2.0,
      "strokeStyle": "solid",
      "roughness": 0.0,
      "opacity": 100.0,
      "groupIds": [],
      "frameId": null,
      "index": "aM",
      "roundness": null,
      "seed": 1271400888,
      "version": 1,
      "versionNonce": 322495452,
      "isDeleted": false,
      "boundElements": null,
      "updated": 1,
      "link": null,
      "locked": false,
      "text": "Try moving a box, editing a label, or drawing another connection.",
      "fontSize": 20.0,
      "fontFamily": 6,
      "textAlign": "left",
      "verticalAlign": "top",
      "containerId": null,
      "originalText": "Try moving a box, editing a label, or drawing another connection.",
      "autoResize": true,
      "lineHeight": 1.25
    }
  ],
  "appState": {
    "gridSize": 20,
    "gridStep": 5,
    "gridModeEnabled": false,
    "viewBackgroundColor": "#ffffff"
  },
  "files": {}
}`})))()}var s;function c(){return(c=e((()=>{s=`{
  "format": "lattice-spreadsheet",
  "version": 1,
  "workbook": {
    "id": "tutorial_attention_results",
    "name": "Attention experiment results",
    "appVersion": "0.25.1",
    "locale": "enUS",
    "styles": {
      "title": {
        "bl": 1,
        "ff": "Georgia",
        "fs": 16,
        "bg": { "rgb": "#475569" },
        "cl": { "rgb": "#FFFFFF" },
        "ht": 2,
        "vt": 2
      },
      "header": {
        "bl": 1,
        "ff": "Inter Variable",
        "bg": { "rgb": "#DCE3EA" },
        "cl": { "rgb": "#1F2937" },
        "ht": 2,
        "vt": 2
      },
      "percent": {
        "n": { "pattern": "0.0%" }
      },
      "summary": {
        "bl": 1,
        "bg": { "rgb": "#E2E8F0" }
      },
      "summaryPercent": {
        "bl": 1,
        "bg": { "rgb": "#E2E8F0" },
        "n": { "pattern": "0.0%" }
      },
      "section": {
        "bl": 1,
        "ff": "Inter Variable",
        "bg": { "rgb": "#CBD5E1" },
        "cl": { "rgb": "#1F2937" },
        "ht": 2
      },
      "demoBold": {
        "bl": 1,
        "bg": { "rgb": "#FEF3C7" }
      },
      "demoItalic": {
        "it": 1,
        "bg": { "rgb": "#DBEAFE" }
      },
      "demoUnderline": {
        "ul": { "s": 1 },
        "bg": { "rgb": "#DCFCE7" }
      },
      "demoFont": {
        "ff": "Courier New",
        "bg": { "rgb": "#FCE7F3" }
      },
      "demoMerged": {
        "bl": 1,
        "it": 1,
        "bg": { "rgb": "#EDE9FE" },
        "cl": { "rgb": "#5B21B6" },
        "ht": 2
      },
      "note": {
        "it": 1,
        "fs": 9,
        "cl": { "rgb": "#64748B" }
      }
    },
    "sheetOrder": ["results"],
    "sheets": {
      "results": {
        "id": "results",
        "name": "Illustrative results",
        "rowCount": 1000,
        "columnCount": 52,
        "cellData": {
          "0": {
            "0": { "v": "Attention experiment results", "t": 1, "s": "title" }
          },
          "1": {
            "0": { "v": "Configuration", "t": 1, "s": "header" },
            "1": { "v": "Heads", "t": 1, "s": "header" },
            "2": { "v": "Accuracy", "t": 1, "s": "header" },
            "3": { "v": "Latency (ms)", "t": 1, "s": "header" },
            "4": { "v": "Throughput", "t": 1, "s": "header" },
            "5": { "v": "vs. baseline", "t": 1, "s": "header" }
          },
          "2": {
            "0": { "v": "Baseline" },
            "1": { "v": 1 },
            "2": { "v": 0.764, "s": "percent" },
            "3": { "v": 12.8 },
            "4": { "v": 780 },
            "5": { "f": "=C3/$C$3", "s": "percent" }
          },
          "3": {
            "0": { "v": "Two heads" },
            "1": { "v": 2 },
            "2": { "v": 0.772, "s": "percent" },
            "3": { "v": 13.1 },
            "4": { "v": 752 },
            "5": { "f": "=C4/$C$3", "s": "percent" }
          },
          "4": {
            "0": { "v": "Four heads" },
            "1": { "v": 4 },
            "2": { "v": 0.786, "s": "percent" },
            "3": { "v": 13.7 },
            "4": { "v": 721 },
            "5": { "f": "=C5/$C$3", "s": "percent" }
          },
          "5": {
            "0": { "v": "Eight heads" },
            "1": { "v": 8 },
            "2": { "v": 0.791, "s": "percent" },
            "3": { "v": 14.4 },
            "4": { "v": 684 },
            "5": { "f": "=C6/$C$3", "s": "percent" }
          },
          "7": {
            "0": { "v": "Mean", "s": "summary" },
            "1": { "f": "=AVERAGE(B3:B6)", "s": "summary" },
            "2": { "f": "=AVERAGE(C3:C6)", "s": "summaryPercent" },
            "3": { "f": "=AVERAGE(D3:D6)", "s": "summary" },
            "4": { "f": "=AVERAGE(E3:E6)", "s": "summary" },
            "5": { "f": "=AVERAGE(F3:F6)", "s": "summaryPercent" }
          },
          "9": {
            "0": { "v": "Formatting examples", "t": 1, "s": "section" }
          },
          "10": {
            "0": { "v": "Bold", "s": "demoBold" },
            "1": { "v": "Italic", "s": "demoItalic" },
            "2": { "v": "Underline", "s": "demoUnderline" },
            "3": { "v": "Courier New", "s": "demoFont" },
            "4": { "v": "Merged cells", "s": "demoMerged" }
          },
          "12": {
            "0": { "v": "Edit a cell, or ask Agent to update C3:C6.", "s": "note" }
          }
        },
        "rowData": {
          "0": { "h": 34 },
          "9": { "h": 26 }
        },
        "columnData": {
          "0": { "w": 168 },
          "1": { "w": 72 },
          "2": { "w": 96 },
          "3": { "w": 112 },
          "4": { "w": 104 },
          "5": { "w": 112 }
        },
        "mergeData": [
          { "startRow": 0, "startColumn": 0, "endRow": 0, "endColumn": 5 },
          { "startRow": 9, "startColumn": 0, "endRow": 9, "endColumn": 5 },
          { "startRow": 10, "startColumn": 4, "endRow": 10, "endColumn": 5 },
          { "startRow": 12, "startColumn": 0, "endRow": 12, "endColumn": 5 }
        ],
        "tabColor": "",
        "hidden": 0,
        "freeze": {
          "xSplit": 0,
          "ySplit": 2,
          "startRow": 2,
          "startColumn": 0
        },
        "zoomRatio": 1,
        "scrollTop": 0,
        "scrollLeft": 0,
        "defaultColumnWidth": 88,
        "defaultRowHeight": 24,
        "rowHeader": { "width": 46 },
        "columnHeader": { "height": 24 },
        "showGridlines": 1,
        "rightToLeft": 0
      }
    }
  }
}
`})))()}var l;function u(){return(u=e((()=>{l=`\\documentclass{article}

\\usepackage[preprint]{neurips}
\\usepackage[utf8]{inputenc}
\\usepackage[T1]{fontenc}
\\usepackage{amsmath,amssymb,amsfonts}
\\usepackage{booktabs}
\\usepackage{graphicx}
\\usepackage{microtype}
\\usepackage{xcolor}
\\usepackage{url}
\\usepackage[colorlinks=true,allcolors=blue!55!black]{hyperref}

\\title{Understanding Attention: A Worked Guide to Transformer Reasoning}
\\author{Lattice Tutorial \\\\
An editable, collaborative example project \\\\
\\texttt{hello@lattice.example}}

\\begin{document}
\\maketitle

\\begin{abstract}
Attention turns a collection of token representations into context-sensitive representations by learning which pieces of information should interact.
This tutorial develops that operation from a small numerical example, connects it to multi-head self-attention and the Transformer block, and surveys several influential extensions.
The manuscript is deliberately written as a compact NeurIPS-style research note so that it can demonstrate editing, citation management, figures, and collaboration inside Lattice.
All diagrams and prose in this project are original teaching material; cited papers remain the sources for architectural and empirical claims.
% Tutorial: revise the final sentence above, then select Build to see the PDF update.
\\end{abstract}

\\section{From sequence models to attention}

A sequence model must decide how information at one position can influence another.
Recurrent neural networks pass a hidden state from left to right, creating a path whose length grows with token distance.
Additive attention introduced a learned alignment mechanism that let a decoder retrieve different encoder states instead of compressing an entire source sentence into one fixed vector \\citep{bahdanau2015neural}.
Multiplicative variants made this retrieval efficient and became a standard component of neural machine translation systems \\citep{luong2015effective}.

The Transformer made a stronger design choice: attention became the principal mechanism for communication between positions, while recurrence and convolution disappeared from the main sequence-processing path \\citep{vaswani2017attention}.
That choice exposes parallel computation during training and gives every pair of positions a direct interaction path within a layer.
It does not make sequence modeling free: dense attention stores a score for every query--key pair, producing quadratic time and memory growth in sequence length.
Later work therefore explores sparse, kernelized, recurrent, and hardware-aware alternatives \\citep{tay2022efficient,choromanski2021rethinking,dao2022flashattention}.

\\section{Scaled dot-product attention}

Let $X\\in\\mathbb{R}^{n\\times d}$ contain one representation for each of $n$ tokens.
Learned projections produce queries, keys, and values,
\\begin{equation}
  Q=XW_Q,\\qquad K=XW_K,\\qquad V=XW_V.
\\end{equation}
The output is
\\begin{equation}
  \\operatorname{Attention}(Q,K,V)
  = \\operatorname{softmax}\\!\\left(\\frac{QK^\\top}{\\sqrt{d_k}}\\right)V.
  \\label{eq:attention}
\\end{equation}
Each row of $QK^\\top$ contains compatibility scores between one query and all keys.
The row-wise softmax converts those scores into non-negative weights that sum to one, and the weighted sum of value vectors forms the output for that query.
The factor $1/\\sqrt{d_k}$ controls score magnitude: if query and key coordinates have roughly unit variance, their dot product variance grows with $d_k$, which can push softmax into regions with very small gradients \\citep{vaswani2017attention}.

\\subsection{A numerical example}

Consider the four-token fragment \`\`attention connects every position.''
For the query at \\emph{connects}, suppose the scaled scores are $[0.4,1.2,0.1,0.8]$.
Applying softmax gives approximately $[0.18,0.41,0.14,0.27]$ after rounding.
The new representation at \\emph{connects} is therefore a convex combination of all four value vectors, with the largest contribution coming from its own value in this illustrative head.
Changing the softmax temperature alters concentration but not the underlying value vectors; the interactive HTML file in this project lets the reader inspect that distinction.

\\begin{figure}[t]
  \\centering
  \\includegraphics[height=.25\\textheight]{figures/scaled-dot-product-attention.png}
  \\hfill
  \\includegraphics[height=.25\\textheight]{figures/multi-head-attention.png}
  \\caption{Scaled dot-product attention (left) and multi-head attention (right), reproduced from Figure~2 of \\citet{vaswani2017attention} with permission from Google for use in scholarly works.}
  \\label{fig:attention-map}
\\end{figure}

\\section{Multi-head attention and Transformer blocks}

A single attention distribution offers one way to route information.
Multi-head attention applies several sets of projections in parallel,
\\begin{align}
  \\operatorname{head}_i &= \\operatorname{Attention}(QW_i^Q,KW_i^K,VW_i^V),\\\\
  \\operatorname{MHA}(Q,K,V) &= \\operatorname{Concat}(\\operatorname{head}_1,\\ldots,\\operatorname{head}_h)W^O.
\\end{align}
Different heads are free to learn different interactions, although a head should not automatically be interpreted as a clean linguistic rule.
Attention visualizations describe routing weights inside a model, not a causal explanation of the model's final prediction.

In an encoder block, multi-head self-attention is followed by a position-wise feed-forward network, with residual connections and normalization around sublayers.
Because self-attention alone is permutation equivariant, the model also receives positional information.
The original Transformer used sinusoidal encodings \\citep{vaswani2017attention}; many later architectures use learned or relative position representations.
Masking changes which keys are visible: bidirectional encoders such as BERT can condition on tokens on both sides \\citep{devlin2019bert}, whereas autoregressive language models mask future positions so generation remains causal \\citep{brown2020language}.

\\section{Where the pattern is used}

The same computation supports several application regimes.
BERT scales bidirectional Transformer encoders and adapts them to language understanding through pretraining and fine-tuning \\citep{devlin2019bert}.
GPT-3 studies autoregressive scaling and in-context task specification without gradient updates at evaluation time \\citep{brown2020language}.
Vision Transformers divide an image into patches and process the resulting sequence with a largely standard Transformer encoder \\citep{dosovitskiy2021image}.
These systems differ in objective, masking, data, and scale, so \`\`uses attention'' is only the beginning of an architectural description.

\\begin{table}[t]
  \\centering
  \\caption{Representative uses of Transformer attention. The table summarizes architectural roles rather than comparing reported scores across incompatible tasks.}
  \\label{tab:applications}
  \\begin{tabular}{@{}llll@{}}
    \\toprule
    System & Input unit & Visibility & Representative use \\\\
    \\midrule
    Transformer & Text token & Encoder / causal & Translation \\\\
    BERT & WordPiece & Bidirectional & Language understanding \\\\
    GPT-3 & Text token & Causal & Autoregressive generation \\\\
    ViT & Image patch & Bidirectional & Image classification \\\\
    \\bottomrule
  \\end{tabular}
\\end{table}

\\section{Efficiency and implementation}

For sequence length $n$, dense attention materializes an $n\\times n$ score matrix.
Approximation methods reduce this cost by restricting interactions or rewriting the softmax computation.
The Performer, for example, approximates softmax attention with random features and computes associations without explicitly storing the full attention matrix \\citep{choromanski2021rethinking}.
The broader design space includes fixed patterns, learned sparsity, low-rank projections, recurrence, and memory mechanisms; a survey by \\citet{tay2022efficient} organizes these approaches and their trade-offs.

Algorithmic complexity is only part of runtime behavior.
FlashAttention computes exact attention while tiling operations to reduce expensive transfers between levels of GPU memory \\citep{dao2022flashattention}.
This distinction is useful when evaluating a claimed improvement: an approximation changes the mathematical operation, whereas an input/output-aware kernel can preserve the operation but execute it more efficiently on specific hardware.
Benchmarks should report sequence length, precision, hardware, memory use, and end-to-end context because asymptotic notation alone cannot predict practical speed.

\\section{What attention does not establish}

Attention weights can be inspected, but inspection does not by itself identify why a model produced an output.
Weights are conditioned on learned representations, interact with residual streams and feed-forward layers, and may be transformed by later blocks.
Likewise, long-range connectivity does not guarantee reliable long-context reasoning: optimization, positional representation, data coverage, and retrieval behavior still matter.
A careful analysis combines mechanistic probes with controlled interventions and task-level evaluation rather than treating one heat map as a complete explanation.

\\section{Reproducible learning workflow}

This repository is also a worked example of a research workspace.
The LaTeX source uses the bundled NeurIPS 2026 preprint style; \\texttt{notes.md} separates reading notes from publication prose; \\texttt{attention-demo.html} provides an interactive explanation; and \\texttt{figures/} contains the cited source panels and a publication-ready PDF copy.
The bibliography gives the Papers panel several records to manage.
Before adding a new factual claim, import or open its source, record the evidence in the notes, make the manuscript change, and review the resulting project history with collaborators.

\\section{Conclusion}

Scaled dot-product attention is a compact routing operation: compare queries with keys, normalize the scores, and mix values.
Multi-head projections, positional information, masking, residual computation, data, and implementation strategy turn that operation into a useful model.
Understanding those surrounding choices prevents the attention equation from becoming an explanation that is simultaneously familiar and incomplete.

\\bibliographystyle{plainnat}
\\bibliography{references}

\\end{document}
`})))()}var d;function f(){return(f=e((()=>{d=`# Markdown component gallery

This document demonstrates the Markdown text styles, blocks, media, math, diagrams, and interactive embeds available in Lattice.
Edit the source on the left or work directly with the formatted document on the right.
Select a block and use its \`+\` button to browse the complete insertion catalog.

## Headings, rich text, and links

### Inline formatting

Combine **strong emphasis**, *italics*, ***bold italics***, ~~revisions~~, \`inline code\`, and a [link to the original paper](https://arxiv.org/abs/1706.03762) in ordinary prose.
Inline math such as $d_k=64$ and $QK^\\top$ stays editable while retaining its LaTeX source.
An escaped character such as \\* remains literal, and an emoji such as 🧭 can sit beside regular text.

> Attention is a routing mechanism: each output combines values according to query–key compatibility.
>
> A block quote can contain more than one paragraph when an explanation needs context.

---

## Callout and accordion

<Callout type="important" title="Attention maps need validation">
Attention weights show routing patterns, but they do not establish causality. Compare them with ablations or attribution methods before drawing a conclusion.
</Callout>

The surrounding explanation remains ordinary Markdown, so it stays easy to scan and edit.
The accordion is only a compact optional aside:

<Accordion title="Why scale attention scores?" defaultOpen>
Scaling keeps the softmax distribution and its gradients well behaved.
</Accordion>

## Lists and tasks

Unordered lists work well for parallel ideas:

- Queries describe what each position is looking for.
- Keys describe what each position can match.
- Values carry the information that gets combined.
  - A nested item can add detail without starting a new section.
  - Another nested item keeps related evidence grouped.

Numbered lists make a sequence explicit:

1. Compute scaled query–key scores.
2. Normalize the scores with softmax.
3. Combine the value vectors using those weights.

Task lists keep research work actionable:

- [x] Add the original Transformer paper.
- [x] Check the dimensions in the attention equation.
- [ ] Compare the explanation with the interactive HTML demo.

## Tables and inline math

| Component | Shape | Purpose |
| --- | --- | --- |
| Queries | $n \\times d_k$ | Express what each token seeks |
| Keys | $n \\times d_k$ | Provide matching features |
| Values | $n \\times d_v$ | Carry information to aggregate |
| Scores | $n \\times n$ | Compare every query with every key |

The Shape column uses inline math rather than code formatting, so subscripts and operators render correctly.

## Display math

The visual editor renders display math while preserving the underlying Markdown source.

$$
\\operatorname{Attention}(Q,K,V)=\\operatorname{softmax}\\left(\\frac{QK^\\top}{\\sqrt{d_k}}\\right)V
$$

## Code block

Fenced code blocks preserve indentation, expose their language, and support syntax highlighting.
This example implements the complete scaled dot-product operation rather than only listing its three equations.

\`\`\`python title="Scaled dot-product attention in NumPy"
import numpy as np

def softmax(values: np.ndarray, axis: int = -1) -> np.ndarray:
    shifted = values - values.max(axis=axis, keepdims=True)
    exponentials = np.exp(shifted)
    return exponentials / exponentials.sum(axis=axis, keepdims=True)

def scaled_dot_product_attention(
    queries: np.ndarray,
    keys: np.ndarray,
    values: np.ndarray,
    mask: np.ndarray | None = None,
) -> tuple[np.ndarray, np.ndarray]:
    key_dimension = keys.shape[-1]
    scores = queries @ keys.swapaxes(-1, -2) / np.sqrt(key_dimension)
    if mask is not None:
        scores = np.where(mask, scores, -np.inf)
    weights = softmax(scores, axis=-1)
    context = weights @ values
    return context, weights
\`\`\`

## Figure

<img src="figures/scaled-dot-product-attention.png" alt="Scaled dot-product attention from Figure 2 of the Transformer paper" width={223} />

## Diagram

\`\`\`mermaid title="From queries and keys to contextual representations"
flowchart LR
  Q[Queries] --> S[Scaled scores]
  K[Keys] --> S
  S --> W[Softmax weights]
  W --> C[Context]
  V[Values] --> C
\`\`\`

## Embedded HTML

An \`html preview\` fence runs HTML, CSS, and JavaScript in a sandboxed inline frame.
Use the buttons in this compact attention demo, then open [attention-demo.html](attention-demo.html) for the full project-sized visualization shown in the next tutorial step.

\`\`\`html preview h=360px title="Embedded attention demo"
<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <style>
    :root { color-scheme: light dark; font-family: system-ui, sans-serif; }
    body { margin: 0; padding: 24px; background: Canvas; color: CanvasText; }
    .tokens { display: flex; flex-wrap: wrap; gap: 8px; }
    button { padding: 8px 12px; border: 1px solid color-mix(in srgb, CanvasText 18%, Canvas); border-radius: 9px; background: Canvas; color: inherit; }
    button[aria-pressed="true"] { border-color: #6757d9; background: #6757d9; color: white; }
    .bars { display: grid; gap: 8px; margin-top: 20px; }
    .bar { display: grid; grid-template-columns: 76px 1fr 42px; gap: 10px; align-items: center; }
    .track { height: 9px; overflow: hidden; border-radius: 99px; background: color-mix(in srgb, CanvasText 10%, Canvas); }
    .fill { height: 100%; border-radius: inherit; background: #6757d9; transition: width 160ms ease-out; }
  </style>
</head>
<body>
  <strong>Select a query token</strong>
  <p>The bars show its illustrative attention distribution.</p>
  <div class="tokens" aria-label="Query token"></div>
  <div class="bars" aria-live="polite"></div>
  <script>
    const tokens = ["attention", "connects", "every", "position"];
    const rows = [
      [0.58, 0.24, 0.12, 0.06],
      [0.14, 0.50, 0.11, 0.25],
      [0.08, 0.17, 0.48, 0.27],
      [0.06, 0.16, 0.29, 0.49]
    ];
    const buttons = document.querySelector(".tokens");
    const bars = document.querySelector(".bars");

    function render(selected) {
      buttons.innerHTML = tokens.map((token, index) =>
        \`<button aria-pressed="\${index === selected}" data-index="\${index}">\${token}</button>\`
      ).join("");
      bars.innerHTML = rows[selected].map((weight, index) => \`
        <div class="bar">
          <span>\${tokens[index]}</span>
          <div class="track"><div class="fill" style="width:\${weight * 100}%"></div></div>
          <output>\${weight.toFixed(2)}</output>
        </div>\`).join("");
      buttons.querySelectorAll("button").forEach(button =>
        button.addEventListener("click", () => render(Number(button.dataset.index)))
      );
    }

    render(1);
  <\/script>
</body>
</html>
\`\`\`

## Footnotes

Footnotes keep supporting context close without overloading the main paragraph.[^components]

[^components]: Type \`/\` on an empty line to browse everything that can be inserted.
`})))()}var p;function m(){return(m=e((()=>{p=`# Example project metadata for the Lattice format preview.
# Lattice keeps its own settings separately; this file is safe to edit.

[project]
title = "Understanding Attention"
kind = "tutorial"
primary_document = "main.tex"
bibliography = "references.bib"
keywords = ["attention", "transformers", "research-writing"]

[preview]
compile_on_save = true
default_view = "split"

[demo]
markdown = "notes.md"
html = "attention-demo.html"
board = "attention-map.excalidraw"
spreadsheet = "attention-results.lattice-sheet"
`})))()}var h;function g(){return(g=e((()=>{h=`@inproceedings{dosovitskiy2021image,
  author        = {Dosovitskiy, Alexey and Beyer, Lucas and Kolesnikov, Alexander and Weissenborn, Dirk and Zhai, Xiaohua and Unterthiner, Thomas and Dehghani, Mostafa and Minderer, Matthias and Heigold, Georg and Gelly, Sylvain and Uszkoreit, Jakob and Houlsby, Neil},
  title         = {An Image is Worth 16x16 Words: Transformers for Image Recognition at Scale},
  booktitle     = {International Conference on Learning Representations},
  year          = {2021},
  eprint        = {2010.11929},
  archiveprefix = {arXiv},
}

@article{tay2022efficient,
  author        = {Tay, Yi and Dehghani, Mostafa and Bahri, Dara and Metzler, Donald},
  title         = {Efficient Transformers: A Survey},
  journal       = {ACM Computing Surveys},
  year          = {2022},
  eprint        = {2009.06732},
  archiveprefix = {arXiv},
}

@inproceedings{dao2022flashattention,
  author        = {Dao, Tri and Fu, Daniel Y. and Ermon, Stefano and Rudra, Atri and R{\\'e}, Christopher},
  title         = {{FlashAttention}: Fast and Memory-Efficient Exact Attention with {IO}-Awareness},
  booktitle     = {Advances in Neural Information Processing Systems},
  year          = {2022},
  eprint        = {2205.14135},
  archiveprefix = {arXiv},
}

@inproceedings{choromanski2021rethinking,
  author        = {Choromanski, Krzysztof and Likhosherstov, Valerii and Dohan, David and Song, Xingyou and Gane, Andreea and Sarlos, Tamas and Hawkins, Peter and Davis, Jared and Mohiuddin, Afroz and Kaiser, Lukasz and Belanger, David and Colwell, Lucy and Weller, Adrian},
  title         = {Rethinking Attention with Performers},
  booktitle     = {International Conference on Learning Representations},
  year          = {2021},
  eprint        = {2009.14794},
  archiveprefix = {arXiv},
}

@inproceedings{brown2020language,
  author        = {Brown, Tom B. and Mann, Benjamin and Ryder, Nick and Subbiah, Melanie and Kaplan, Jared and Dhariwal, Prafulla and Neelakantan, Arvind and Shyam, Pranav and Sastry, Girish and Askell, Amanda and others},
  title         = {Language Models are Few-Shot Learners},
  booktitle     = {Advances in Neural Information Processing Systems},
  year          = {2020},
  eprint        = {2005.14165},
  archiveprefix = {arXiv},
}

@inproceedings{devlin2019bert,
  author        = {Devlin, Jacob and Chang, Ming-Wei and Lee, Kenton and Toutanova, Kristina},
  title         = {{BERT}: Pre-training of Deep Bidirectional Transformers for Language Understanding},
  booktitle     = {Proceedings of the 2019 Conference of the North American Chapter of the Association for Computational Linguistics},
  year          = {2019},
  eprint        = {1810.04805},
  archiveprefix = {arXiv},
}

@inproceedings{vaswani2017attention,
  author        = {Vaswani, Ashish and Shazeer, Noam and Parmar, Niki and Uszkoreit, Jakob and Jones, Llion and Gomez, Aidan N. and Kaiser, Lukasz and Polosukhin, Illia},
  title         = {Attention Is All You Need},
  booktitle     = {Advances in Neural Information Processing Systems},
  year          = {2017},
  eprint        = {1706.03762},
  archiveprefix = {arXiv},
}

@inproceedings{bahdanau2015neural,
  author        = {Bahdanau, Dzmitry and Cho, Kyunghyun and Bengio, Yoshua},
  title         = {Neural Machine Translation by Jointly Learning to Align and Translate},
  booktitle     = {International Conference on Learning Representations},
  year          = {2015},
  eprint        = {1409.0473},
  archiveprefix = {arXiv},
}

@inproceedings{luong2015effective,
  author        = {Luong, Thang and Pham, Hieu and Manning, Christopher D.},
  title         = {Effective Approaches to Attention-based Neural Machine Translation},
  booktitle     = {Proceedings of the 2015 Conference on Empirical Methods in Natural Language Processing},
  year          = {2015},
}
`})))()}var _;function v(){return(v=e((()=>{_=`import katex from 'katex';
import 'katex/dist/katex.min.css';
import type { CSSProperties, ReactNode } from 'react';
import type { DesignSystem, Page, SlideMeta } from '@open-slide/core';

export const design: DesignSystem = {
  palette: {
    bg: '#fffdf8',
    text: '#29242d',
    accent: '#0087b2',
  },
  fonts: {
    display: '"STIX Two Text", "KaTeX_Main", Georgia, serif',
    body: '"Inter Variable", Inter, -apple-system, BlinkMacSystemFont, sans-serif',
  },
  typeScale: { hero: 104, body: 28 },
  radius: 14,
};

const C = {
  bg: '#fffdf8',
  ink: '#29242d',
  muted: '#716a74',
  blue: '#0087b2',
  blueBg: 'rgba(0, 135, 178, 0.08)',
  blueBorder: 'rgba(0, 135, 178, 0.25)',
  green: '#4d9a3e',
  greenBg: 'rgba(77, 154, 62, 0.08)',
  greenBorder: 'rgba(77, 154, 62, 0.25)',
  red: '#c9535b',
  redBg: 'rgba(201, 83, 91, 0.08)',
  redBorder: 'rgba(201, 83, 91, 0.25)',
  purple: '#6573c8',
  purpleBg: 'rgba(101, 115, 200, 0.08)',
  purpleBorder: 'rgba(101, 115, 200, 0.25)',
  display: '"STIX Two Text", "KaTeX_Main", Georgia, serif',
  body: '"Inter Variable", Inter, -apple-system, BlinkMacSystemFont, sans-serif',
};

const frameStyle: CSSProperties = {
  width: '100%',
  height: '100%',
  boxSizing: 'border-box',
  position: 'relative',
  overflow: 'hidden',
  padding: '76px 92px 60px',
  background: C.bg,
  color: C.ink,
  fontFamily: C.body,
};

const Frame = ({ children }: { children: ReactNode }) => <div style={frameStyle}>{children}</div>;

const Pill = ({ children, tone = 'blue' }: { children: ReactNode; tone?: 'blue' | 'green' | 'red' | 'purple' }) => {
  const colors = {
    blue: { color: C.blue, background: C.blueBg, border: C.blueBorder },
    green: { color: C.green, background: C.greenBg, border: C.greenBorder },
    red: { color: C.red, background: C.redBg, border: C.redBorder },
    purple: { color: C.purple, background: C.purpleBg, border: C.purpleBorder },
  }[tone];
  return (
    <span
      style={{
        padding: '9px 18px',
        border: \`1px solid \${colors.border}\`,
        borderRadius: 999,
        background: colors.background,
        color: colors.color,
        fontSize: 18,
        fontWeight: 750,
        letterSpacing: '0.11em',
        textTransform: 'uppercase',
      }}
    >
      {children}
    </span>
  );
};

const Footer = ({ page }: { page: number }) => (
  <div
    style={{
      position: 'absolute',
      right: 60,
      bottom: 34,
      color: C.muted,
      fontSize: 18,
      letterSpacing: '0.08em',
    }}
  >
    {String(page).padStart(2, '0')} / 02
  </div>
);

const attentionFormula = katex.renderToString(
  String.raw\`\\operatorname{Attention}(Q,K,V)=\\operatorname{softmax}\\!\\left(\\frac{QK^{\\mathsf T}}{\\sqrt{d_k}}\\right)V\`,
  { displayMode: true, throwOnError: false, strict: false },
);

const Cover: Page = () => (
  <Frame>
    <div
      style={{
        position: 'absolute',
        top: -250,
        right: -120,
        width: 620,
        height: 620,
        border: \`1px solid \${C.blueBorder}\`,
        borderRadius: '50%',
      }}
    />
    <div
      style={{
        position: 'absolute',
        right: 170,
        bottom: -300,
        width: 560,
        height: 560,
        border: \`1px solid \${C.redBorder}\`,
        borderRadius: '50%',
      }}
    />
    <div style={{ display: 'flex', gap: 12 }}>
      <Pill>Lattice tutorial</Pill>
      <Pill tone="purple">Open Slide · React + TSX</Pill>
    </div>
    <div style={{ maxWidth: 1420, marginTop: 168 }}>
      <h1
        style={{
          margin: 0,
          fontFamily: C.display,
          fontSize: 126,
          fontWeight: 700,
          lineHeight: 0.98,
          letterSpacing: '-0.045em',
        }}
      >
        Understanding{' '}
        <span
          style={{
            background: \`linear-gradient(135deg, \${C.blue} 0%, \${C.purple} 48%, \${C.red} 100%)\`,
            WebkitBackgroundClip: 'text',
            WebkitTextFillColor: 'transparent',
            fontStyle: 'italic',
          }}
        >
          attention
        </span>
      </h1>
      <p style={{ maxWidth: 980, margin: '38px 0 0', color: C.muted, fontSize: 34, lineHeight: 1.45 }}>
        A live research presentation you can inspect, revise with Agent, and present from Lattice.
      </p>
    </div>
    <div style={{ position: 'absolute', left: 92, bottom: 62, display: 'flex', gap: 12 }}>
      <Pill>Inspect</Pill>
      <Pill tone="green">Agent</Pill>
      <Pill tone="red">Present</Pill>
    </div>
    <Footer page={1} />
  </Frame>
);

const AttentionFlow: Page = () => (
  <Frame>
    <Pill>The core idea · query, key, value</Pill>
    <h2
      style={{
        maxWidth: 1260,
        margin: '28px 0 0',
        fontFamily: C.display,
        fontSize: 70,
        lineHeight: 1.08,
        letterSpacing: '-0.035em',
      }}
    >
      Let the query choose its context
    </h2>
    <p style={{ margin: '18px 0 0', color: C.muted, fontSize: 27 }}>
      Attention scores available signals, then mixes the most useful values.
    </p>
    <div
      style={{
        display: 'grid',
        gridTemplateColumns: '1fr 82px 1fr 82px 1fr',
        alignItems: 'center',
        marginTop: 76,
      }}
    >
      <div style={{ minHeight: 300, padding: '34px 38px', border: \`1px solid \${C.blueBorder}\`, borderLeft: \`5px solid \${C.blue}\`, borderRadius: 14, background: C.blueBg }}>
        <div style={{ color: C.blue, fontSize: 18, fontWeight: 750, letterSpacing: '0.12em' }}>01 · QUERY</div>
        <h3 style={{ margin: '58px 0 14px', fontFamily: C.display, fontSize: 48 }}>Ask</h3>
        <p style={{ margin: 0, color: C.muted, fontSize: 25, lineHeight: 1.45 }}>What information matters right now?</p>
      </div>
      <div style={{ color: C.blue, fontFamily: C.display, fontSize: 54, textAlign: 'center' }}>→</div>
      <div style={{ minHeight: 300, padding: '34px 38px', border: \`1px solid \${C.purpleBorder}\`, borderLeft: \`5px solid \${C.purple}\`, borderRadius: 14, background: C.purpleBg }}>
        <div style={{ color: C.purple, fontSize: 18, fontWeight: 750, letterSpacing: '0.12em' }}>02 · KEYS</div>
        <h3 style={{ margin: '58px 0 14px', fontFamily: C.display, fontSize: 48 }}>Score</h3>
        <p style={{ margin: 0, color: C.muted, fontSize: 25, lineHeight: 1.45 }}>Compare the query with every signal.</p>
      </div>
      <div style={{ color: C.red, fontFamily: C.display, fontSize: 54, textAlign: 'center' }}>→</div>
      <div style={{ minHeight: 300, padding: '34px 38px', border: \`1px solid \${C.redBorder}\`, borderLeft: \`5px solid \${C.red}\`, borderRadius: 14, background: C.redBg }}>
        <div style={{ color: C.red, fontSize: 18, fontWeight: 750, letterSpacing: '0.12em' }}>03 · VALUES</div>
        <h3 style={{ margin: '58px 0 14px', fontFamily: C.display, fontSize: 48 }}>Mix</h3>
        <p style={{ margin: 0, color: C.muted, fontSize: 25, lineHeight: 1.45 }}>Combine values using those weights.</p>
      </div>
    </div>
    <div
      style={{
        minHeight: 150,
        marginTop: 42,
        padding: '22px 34px',
        border: \`1px solid \${C.greenBorder}\`,
        borderRadius: 12,
        background: C.greenBg,
        display: 'grid',
        gridTemplateColumns: '290px 1fr',
        alignItems: 'center',
      }}
    >
      <div style={{ color: C.green, fontSize: 17, fontWeight: 750, lineHeight: 1.45, letterSpacing: '0.1em' }}>
        SCALED DOT-PRODUCT ATTENTION
      </div>
      <div
        aria-label="Attention of Q, K, and V equals softmax of Q K transpose over the square root of d k, times V"
        style={{ color: C.ink, fontSize: 42, textAlign: 'center' }}
        dangerouslySetInnerHTML={{ __html: attentionFormula }}
      />
    </div>
    <Footer page={2} />
  </Frame>
);

export const meta: SlideMeta = { title: 'Understanding attention' };
export const notes = [
  'Introduce the tutorial deck and explain that it is part of the research project.',
  'Connect query, key, and value to the accompanying tutorial manuscript.',
];
export default [Cover, AttentionFlow] satisfies Page[];
`})))()}var y,b;function x(){return(x=e((()=>{y=[{file:`main.tex`,find:`reproduced from Figure~2 of \\citet{vaswani2017attention} with permission from Google for use in scholarly works.`,replace:`redrawn for Lattice after Figure~2 of \\citet{vaswani2017attention}.`},{file:`main.tex`,find:`\\texttt{figures/} contains the cited source panels and a publication-ready PDF copy.`,replace:`\\texttt{figures/} contains redrawn panels and a publication-ready PDF copy.`},{file:`notes.md`,find:`alt="Scaled dot-product attention from Figure 2 of the Transformer paper"`,replace:`alt="Scaled dot-product attention, redrawn after Figure 2 of the Transformer paper"`},{file:`main.tex`,find:`% Tutorial: revise the final sentence above, then select Build to see the PDF update.`,replace:`% Demo: builds here are simulated, so the PDF keeps its text. Select Build to see how Lattice explains the mistyped command below.`},{file:`main.tex`,find:"Consider the four-token fragment ``attention connects every position.''\nFor the query at \\emph{connects}",replace:`% Demo: select this paragraph, then choose Proofread in the toolbar that appears.
Consider the four-token fragment \`\`attention connects every position.''
For a example query at \\emph{connects}`},{file:`main.tex`,find:`Changing the softmax temperature`,replace:`Changing teh softmax temperature`}],b={"//":"Edits the demo makes to the bundled tutorial (src-tauri/templates/tutorial), applied by tools/web-demo/demo-project.ts and by `node scripts/web-demo-content.mjs` before it compiles the PDF. Each `find` must occur exactly once. The figures are Lattice's own drawings (figures/), so the captions say so; the numerical example carries two slips for Proofread to catch (tools/mock-backend/text-tasks.ts), and the abstract's Build hint says builds are simulated.",edits:y}})))()}var S;function C(){return(C=e((()=>{S=`% partial rewrite of the LaTeX2e package for submissions to the
% Conference on Neural Information Processing Systems (NeurIPS):
%
% - uses more LaTeX conventions
% - line numbers at submission time replaced with aligned numbers from
%   lineno package
% - \\nipsfinalcopy replaced with [final] package option
% - automatically loads times package for authors
% - loads natbib automatically; this can be suppressed with the
%   [nonatbib] package option
% - adds foot line to first page identifying the conference
% - adds preprint option for submission to e.g. arXiv
% - conference acronym modified
% - update foot line to display the track name
%
% Roman Garnett (garnett@wustl.edu) and the many authors of
% nips15submit_e.sty, including MK and drstrip@sandia
%
% last revision: January 2026

\\NeedsTeXFormat{LaTeX2e}
\\ProvidesPackage{neurips_2026}[2026-01-29 NeurIPS 2026 submission/camera-ready style file]

% declare final option, which creates camera-ready copy
\\newif\\if@neuripsfinal\\@neuripsfinalfalse
\\DeclareOption{final}{
  \\@neuripsfinaltrue
  \\@anonymousfalse
}

% declare nonatbib option, which does not load natbib in case of
% package clash (users can pass options to natbib via
% \\PassOptionsToPackage)
\\newif\\if@natbib\\@natbibtrue
\\DeclareOption{nonatbib}{
  \\@natbibfalse
}

% declare preprint option, which creates a preprint version ready for
% upload to, e.g., arXiv
\\newif\\if@preprint\\@preprintfalse
\\DeclareOption{preprint}{
  \\@preprinttrue
  \\@anonymousfalse
}

% determine the track of the paper in camera-ready mode
\\newif\\if@main\\@maintrue
\\DeclareOption{main}{
  \\@maintrue
  \\newcommand{\\@trackname}{\\@neuripsordinal\\ Conference on Neural Information Processing Systems (NeurIPS \\@neuripsyear).}
}
\\newif\\if@position\\@positionfalse
\\DeclareOption{position}{
  \\@positiontrue
  \\newcommand{\\@trackname}{\\@neuripsordinal\\ Conference on Neural Information Processing Systems (NeurIPS \\@neuripsyear). Position Paper Track.}
}
\\newif\\if@eandd\\@eanddfalse
\\DeclareOption{eandd}{
  \\@eanddtrue
\\if@neuripsfinal\\@anonymousfalse\\else\\if@preprint\\@anonymousfalse\\else\\@anonymoustrue\\fi\\fi
  \\newcommand{\\@trackname}{\\@neuripsordinal\\ Conference on Neural Information Processing Systems (NeurIPS \\@neuripsyear). Track on Evaluations and Datasets.} 
}
\\newif\\if@creativeai\\@creativeaifalse
\\DeclareOption{creativeai}{
  \\@creativeaitrue
  \\@anonymousfalse
  \\newcommand{\\@trackname}{\\@neuripsordinal\\ Conference on Neural Information Processing Systems (NeurIPS \\@neuripsyear). Creative AI Track.}
}
\\newif\\if@education\\@educationfalse
\\DeclareOption{education}{
  \\@educationtrue
  \\@anonymousfalse
  \\newcommand{\\@trackname}{\\@neuripsordinal\\ Conference on Neural Information Processing Systems (NeurIPS \\@neuripsyear). Education Track.}
}

% For anonymous or non-anonymous
\\newif\\if@anonymous\\@anonymoustrue

% For workshop papers
\\newcommand{\\@workshoptitle}{}
\\newcommand{\\workshoptitle}[1]{\\renewcommand{\\@workshoptitle}{#1}}

\\newif\\if@workshop\\@workshopfalse
\\DeclareOption{sglblindworkshop}{
  \\@workshoptrue
  \\@anonymousfalse
  \\newcommand{\\@trackname}{\\@neuripsordinal\\ Conference on Neural Information Processing Systems (NeurIPS \\@neuripsyear). Workshop: \\@workshoptitle.}
}
\\DeclareOption{dblblindworkshop}{
  \\@workshoptrue
  \\newcommand{\\@trackname}{\\@neuripsordinal\\ Conference on Neural Information Processing Systems (NeurIPS \\@neuripsyear). Workshop: \\@workshoptitle.}
}
\\DeclareOption{nonanonymous}{
  \\@anonymousfalse
}

\\ProcessOptions\\relax

% fonts
\\renewcommand{\\rmdefault}{ptm}
\\renewcommand{\\sfdefault}{phv}

% change this every year for notice string at bottom
\\newcommand{\\@neuripsordinal}{40th}
\\newcommand{\\@neuripsyear}{2026}
\\newcommand{\\@neuripslocation}{Sydney}

% acknowledgments
\\usepackage{environ}
\\newcommand{\\acksection}{\\section*{Acknowledgments and Disclosure of Funding}}
\\NewEnviron{ack}{%
  \\acksection
  \\BODY
}


% load natbib unless told otherwise
\\if@natbib
  \\RequirePackage{natbib}
\\fi





% set page geometry
\\usepackage[verbose=true,letterpaper]{geometry}
\\AtBeginDocument{
  \\newgeometry{
    textheight=9in,
    textwidth=5.5in,
    top=1in,
    headheight=12pt,
    headsep=25pt,
    footskip=30pt
  }
  \\@ifpackageloaded{fullpage}
    {\\PackageWarning{neurips_2026}{fullpage package not allowed! Overwriting formatting.}}
    {}
}

\\widowpenalty=10000
\\clubpenalty=10000
\\flushbottom
\\sloppy


% font sizes with reduced leading
\\renewcommand{\\normalsize}{%
  \\@setfontsize\\normalsize\\@xpt\\@xipt
  \\abovedisplayskip      7\\p@ \\@plus 2\\p@ \\@minus 5\\p@
  \\abovedisplayshortskip \\z@ \\@plus 3\\p@
  \\belowdisplayskip      \\abovedisplayskip
  \\belowdisplayshortskip 4\\p@ \\@plus 3\\p@ \\@minus 3\\p@
}
\\normalsize
\\renewcommand{\\small}{%
  \\@setfontsize\\small\\@ixpt\\@xpt
  \\abovedisplayskip      6\\p@ \\@plus 1.5\\p@ \\@minus 4\\p@
  \\abovedisplayshortskip \\z@  \\@plus 2\\p@
  \\belowdisplayskip      \\abovedisplayskip
  \\belowdisplayshortskip 3\\p@ \\@plus 2\\p@   \\@minus 2\\p@
}
\\renewcommand{\\footnotesize}{\\@setfontsize\\footnotesize\\@ixpt\\@xpt}
\\renewcommand{\\scriptsize}{\\@setfontsize\\scriptsize\\@viipt\\@viiipt}
\\renewcommand{\\tiny}{\\@setfontsize\\tiny\\@vipt\\@viipt}
\\renewcommand{\\large}{\\@setfontsize\\large\\@xiipt{14}}
\\renewcommand{\\Large}{\\@setfontsize\\Large\\@xivpt{16}}
\\renewcommand{\\LARGE}{\\@setfontsize\\LARGE\\@xviipt{20}}
\\renewcommand{\\huge}{\\@setfontsize\\huge\\@xxpt{23}}
\\renewcommand{\\Huge}{\\@setfontsize\\Huge\\@xxvpt{28}}


% Force \\tiny to be no smaller than 6pt
\\renewcommand{\\tiny}{\\fontsize{6pt}{7pt}\\selectfont}

% Force \\scriptsize to be no smaller than 7pt
\\renewcommand{\\scriptsize}{\\fontsize{7pt}{8pt}\\selectfont}

% Force \\footnotesize to be no smaller than 8pt
\\renewcommand{\\footnotesize}{\\fontsize{8pt}{9.5pt}\\selectfont}

% sections with less space
\\providecommand{\\section}{}
\\renewcommand{\\section}{%
  \\@startsection{section}{1}{\\z@}%
                {-2.0ex \\@plus -0.5ex \\@minus -0.2ex}%
                { 1.5ex \\@plus  0.3ex \\@minus  0.2ex}%
                {\\large\\bf\\raggedright}%
}
\\providecommand{\\subsection}{}
\\renewcommand{\\subsection}{%
  \\@startsection{subsection}{2}{\\z@}%
                {-1.8ex \\@plus -0.5ex \\@minus -0.2ex}%
                { 0.8ex \\@plus  0.2ex}%
                {\\normalsize\\bf\\raggedright}%
}
\\providecommand{\\subsubsection}{}
\\renewcommand{\\subsubsection}{%
  \\@startsection{subsubsection}{3}{\\z@}%
                {-1.5ex \\@plus -0.5ex \\@minus -0.2ex}%
                { 0.5ex \\@plus  0.2ex}%
                {\\normalsize\\bf\\raggedright}%
}
\\providecommand{\\paragraph}{}
\\renewcommand{\\paragraph}{%
  \\@startsection{paragraph}{4}{\\z@}%
                {1.5ex \\@plus 0.5ex \\@minus 0.2ex}%
                {-1em}%
                {\\normalsize\\bf}%
}
\\providecommand{\\subparagraph}{}
\\renewcommand{\\subparagraph}{%
  \\@startsection{subparagraph}{5}{\\z@}%
                {1.5ex \\@plus 0.5ex \\@minus 0.2ex}%
                {-1em}%
                {\\normalsize\\bf}%
}
\\providecommand{\\subsubsubsection}{}
\\renewcommand{\\subsubsubsection}{%
  \\vskip5pt{\\noindent\\normalsize\\rm\\raggedright}%
}

% float placement
\\renewcommand{\\topfraction      }{0.85}
\\renewcommand{\\bottomfraction   }{0.4}
\\renewcommand{\\textfraction     }{0.1}
\\renewcommand{\\floatpagefraction}{0.7}

\\newlength{\\@neuripsabovecaptionskip}\\setlength{\\@neuripsabovecaptionskip}{7\\p@}
\\newlength{\\@neuripsbelowcaptionskip}\\setlength{\\@neuripsbelowcaptionskip}{\\z@}

\\setlength{\\abovecaptionskip}{\\@neuripsabovecaptionskip}
\\setlength{\\belowcaptionskip}{\\@neuripsbelowcaptionskip}

% swap above/belowcaptionskip lengths for tables
\\renewenvironment{table}
  {\\setlength{\\abovecaptionskip}{\\@neuripsbelowcaptionskip}%
   \\setlength{\\belowcaptionskip}{\\@neuripsabovecaptionskip}%
   \\@float{table}}
  {\\end@float}

% footnote formatting
\\setlength{\\footnotesep }{6.65\\p@}
\\setlength{\\skip\\footins}{9\\p@ \\@plus 4\\p@ \\@minus 2\\p@}
\\renewcommand{\\footnoterule}{\\kern-3\\p@ \\hrule width 12pc \\kern 2.6\\p@}
\\setcounter{footnote}{0}

% paragraph formatting
\\setlength{\\parindent}{\\z@}
\\setlength{\\parskip  }{5.5\\p@}

% list formatting
\\setlength{\\topsep       }{4\\p@ \\@plus 1\\p@   \\@minus 2\\p@}
\\setlength{\\partopsep    }{1\\p@ \\@plus 0.5\\p@ \\@minus 0.5\\p@}
\\setlength{\\itemsep      }{2\\p@ \\@plus 1\\p@   \\@minus 0.5\\p@}
\\setlength{\\parsep       }{2\\p@ \\@plus 1\\p@   \\@minus 0.5\\p@}
\\setlength{\\leftmargin   }{3pc}
\\setlength{\\leftmargini  }{\\leftmargin}
\\setlength{\\leftmarginii }{2em}
\\setlength{\\leftmarginiii}{1.5em}
\\setlength{\\leftmarginiv }{1.0em}
\\setlength{\\leftmarginv  }{0.5em}
\\def\\@listi  {\\leftmargin\\leftmargini}
\\def\\@listii {\\leftmargin\\leftmarginii
              \\labelwidth\\leftmarginii
              \\advance\\labelwidth-\\labelsep
              \\topsep  2\\p@ \\@plus 1\\p@    \\@minus 0.5\\p@
              \\parsep  1\\p@ \\@plus 0.5\\p@ \\@minus 0.5\\p@
              \\itemsep \\parsep}
\\def\\@listiii{\\leftmargin\\leftmarginiii
              \\labelwidth\\leftmarginiii
              \\advance\\labelwidth-\\labelsep
              \\topsep    1\\p@ \\@plus 0.5\\p@ \\@minus 0.5\\p@
              \\parsep    \\z@
              \\partopsep 0.5\\p@ \\@plus 0\\p@ \\@minus 0.5\\p@
              \\itemsep \\topsep}
\\def\\@listiv {\\leftmargin\\leftmarginiv
              \\labelwidth\\leftmarginiv
              \\advance\\labelwidth-\\labelsep}
\\def\\@listv  {\\leftmargin\\leftmarginv
              \\labelwidth\\leftmarginv
              \\advance\\labelwidth-\\labelsep}
\\def\\@listvi {\\leftmargin\\leftmarginvi
              \\labelwidth\\leftmarginvi
              \\advance\\labelwidth-\\labelsep}

% create title
\\providecommand{\\maketitle}{}
\\renewcommand{\\maketitle}{%
  \\par
  \\begingroup
    \\renewcommand{\\thefootnote}{\\fnsymbol{footnote}}
    % for perfect author name centering
    \\renewcommand{\\@makefnmark}{\\hbox to \\z@{$^{\\@thefnmark}$\\hss}}
    % The footnote-mark was overlapping the footnote-text,
    % added the following to fix this problem               (MK)
    \\long\\def\\@makefntext##1{%
      \\parindent 1em\\noindent
      \\hbox to 1.8em{\\hss $\\m@th ^{\\@thefnmark}$}##1
    }
    \\thispagestyle{empty}
    \\@maketitle
    \\@thanks
    \\@notice
  \\endgroup
  \\let\\maketitle\\relax
  \\let\\thanks\\relax
}

% rules for title box at top of first page
\\newcommand{\\@toptitlebar}{
  \\hrule height 4\\p@
  \\vskip 0.25in
  \\vskip -\\parskip%
}
\\newcommand{\\@bottomtitlebar}{
  \\vskip 0.29in
  \\vskip -\\parskip
  \\hrule height 1\\p@
  \\vskip 0.09in%
}

% create title (includes both anonymized and non-anonymized versions)
\\providecommand{\\@maketitle}{}
\\renewcommand{\\@maketitle}{%
  \\vbox{%
    \\hsize\\textwidth
    \\linewidth\\hsize
    \\vskip 0.1in
    \\@toptitlebar
    \\centering
    {\\LARGE\\bf \\@title\\par}
    \\@bottomtitlebar
    \\if@anonymous
      \\begin{tabular}[t]{c}\\bf\\rule{\\z@}{24\\p@}
        Anonymous Author(s) \\\\
        Affiliation \\\\
        Address \\\\
        \\texttt{email} \\\\
      \\end{tabular}%
    \\else
      \\def\\And{%
        \\end{tabular}\\hfil\\linebreak[0]\\hfil%
        \\begin{tabular}[t]{c}\\bf\\rule{\\z@}{24\\p@}\\ignorespaces%
      }
      \\def\\AND{%
        \\end{tabular}\\hfil\\linebreak[4]\\hfil%
        \\begin{tabular}[t]{c}\\bf\\rule{\\z@}{24\\p@}\\ignorespaces%
      }
      \\begin{tabular}[t]{c}\\bf\\rule{\\z@}{24\\p@}\\@author\\end{tabular}%
    \\fi
    \\vskip 0.3in \\@minus 0.1in
  }
}

% add conference notice to bottom of first page
\\newcommand{\\ftype@noticebox}{8}
\\newcommand{\\@notice}{%
  % give a bit of extra room back to authors on first page
  \\enlargethispage{2\\baselineskip}%
  \\@float{noticebox}[b]%
    \\footnotesize\\@noticestring%
  \\end@float%
}

% abstract styling
\\renewenvironment{abstract}%
{%
  \\vskip 0.075in%
  \\centerline%
  {\\large\\bf Abstract}%
  \\vspace{0.5ex}%
  \\begin{quote}%
}
{
  \\par%
  \\end{quote}%
  \\vskip 1ex%
}

% For the paper checklist
\\newcommand{\\answerYes}[1][]{\\textcolor{blue}{[Yes]#1}}
\\newcommand{\\answerNo}[1][]{\\textcolor{orange}{[No]#1}}
\\newcommand{\\answerNA}[1][]{\\textcolor{gray}{[N/A]#1}}
\\newcommand{\\answerTODO}[1][]{\\textcolor{red}{\\bf [TODO]}}
\\newcommand{\\justificationTODO}[1][]{\\textcolor{red}{\\bf [TODO]}}

% handle tweaks for camera-ready copy vs. submission copy
\\if@preprint
  \\newcommand{\\@noticestring}{%
    Preprint.%
  }
\\else
  \\if@neuripsfinal
    \\newcommand{\\@noticestring}{
      \\@trackname
    }
  \\else
    \\newcommand{\\@noticestring}{%
      Submitted to \\@neuripsordinal\\/ Conference on Neural Information Processing Systems (NeurIPS \\@neuripsyear). Do not distribute.%
    }

    % hide the acknowledgements
    \\NewEnviron{hide}{}
    \\let\\ack\\hide
    \\let\\endack\\endhide

    % line numbers for submission
    \\RequirePackage{lineno}
    \\linenumbers

    % fix incompatibilities between lineno and amsmath, if required, by
    % transparently wrapping linenomath environments around amsmath
    % environments
    \\AtBeginDocument{%
      \\@ifpackageloaded{amsmath}{%
        \\newcommand*\\patchAmsMathEnvironmentForLineno[1]{%
          \\expandafter\\let\\csname old#1\\expandafter\\endcsname\\csname #1\\endcsname
          \\expandafter\\let\\csname oldend#1\\expandafter\\endcsname\\csname end#1\\endcsname
          \\renewenvironment{#1}%
                          {\\linenomath\\csname old#1\\endcsname}%
                          {\\csname oldend#1\\endcsname\\endlinenomath}%
        }%
        \\newcommand*\\patchBothAmsMathEnvironmentsForLineno[1]{%
          \\patchAmsMathEnvironmentForLineno{#1}%
          \\patchAmsMathEnvironmentForLineno{#1*}%
        }%
        \\patchBothAmsMathEnvironmentsForLineno{equation}%
        \\patchBothAmsMathEnvironmentsForLineno{align}%
        \\patchBothAmsMathEnvironmentsForLineno{flalign}%
        \\patchBothAmsMathEnvironmentsForLineno{alignat}%
        \\patchBothAmsMathEnvironmentsForLineno{gather}%
        \\patchBothAmsMathEnvironmentsForLineno{multline}%
      }
      {}
    }
  \\fi
\\fi


\\endinput
`})))()}var w;function T(){return(T=e((()=>{w=`# Figure attribution

\`scaled-dot-product-attention.png\`, \`multi-head-attention.png\` and \`attention-figure-2.pdf\` are Lattice's own drawings of scaled dot-product attention and multi-head attention, made for this demo after the operations described in:

Ashish Vaswani, Noam Shazeer, Niki Parmar, Jakob Uszkoreit, Llion Jones, Aidan N. Gomez, Łukasz Kaiser, and Illia Polosukhin.
“Attention Is All You Need.”
Advances in Neural Information Processing Systems 30, 2017.
https://arxiv.org/abs/1706.03762

They are drawn in TikZ (\`tools/web-demo/content/figures/attention-figures.tex\` in Lattice's repository) and licensed under Apache-2.0 with the rest of Lattice.
`})))()}var E;function D(){return(D=e((()=>{E=new URL(`scaled-dot-product-attention-DVVicHlq.png`,import.meta.url).href})))()}var O;function k(){return(k=e((()=>{O=new URL(`multi-head-attention-BLPwlDZZ.png`,import.meta.url).href})))()}var A;function j(){return(j=e((()=>{A=new URL(`attention-figure-2-DrcWWPsV.pdf`,import.meta.url).href})))()}async function M(){let e=new Map(t(`tutorial`,N));for(let{file:t,find:n,replace:r}of b.edits){let i=String(e.get(t)??``);if(i.split(n).length!==2)throw Error(`The demo's ${t} no longer holds the text content/overrides.json edits.`);e.set(t,i.replace(n,()=>r))}return e.set(`figures/ATTRIBUTION.md`,w),await Promise.all(P.map(async([t,n])=>{e.set(t,new Uint8Array(await(await fetch(n)).arrayBuffer()))})),e.set(`neurips.sty`,S.replace(`\\ProvidesPackage{neurips_2026}`,`\\ProvidesPackage{neurips}`)),e}var N,P;function F(){return(F=e((()=>{i(),o(),c(),u(),f(),m(),g(),v(),n(),x(),C(),T(),D(),k(),j(),N=Object.assign({"../../src-tauri/templates/tutorial/attention-demo.html":r,"../../src-tauri/templates/tutorial/attention-map.excalidraw":a,"../../src-tauri/templates/tutorial/attention-results.lattice-sheet":s,"../../src-tauri/templates/tutorial/main.tex":l,"../../src-tauri/templates/tutorial/notes.md":d,"../../src-tauri/templates/tutorial/project.toml":p,"../../src-tauri/templates/tutorial/references.bib":h,"../../src-tauri/templates/tutorial/slides/understanding-attention/index.tsx":_}),P=[[`figures/scaled-dot-product-attention.png`,E],[`figures/multi-head-attention.png`,O],[`figures/attention-figure-2.pdf`,A]]})))()}F();export{M as demoTutorialFiles};