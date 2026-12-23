/** What a file panel's header asks of App to build and run: `TrellisBridge`'s half for Build and Run. */
export type TrellisBuildBridge = {
  /** Build the project for `key` (made the active document first), and bring the PDF panel up. */
  build: (key: string, options?: { clean?: boolean; beside?: string }) => void;
  /** Whether the project's PDF is in its own window, where builds show (src/app/pdf-window-state.ts). */
  pdfInWindow: () => boolean;
  /** Keep `engine` for the main file `document` (`null`: the project's) and build it again. */
  chooseEngine: (document: string, engine: string | null) => void;
  stopBuild: () => void;
  /** Run a code file in a terminal tab of its own (the Run button), saving it first. */
  run: (key: string) => void;
  /** Interrupt a file's run (⌃C into its terminal). */
  stopRun: (key: string) => void;
  /** Open the dialog that sets the command `key` runs with. */
  editRunCommand: (key: string) => void;
  /** Open the last build's next problem in its source, as F8 does. */
  nextBuildProblem: () => void;
};
