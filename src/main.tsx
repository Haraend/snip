import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { CrashScreen } from "./components/crash";
import { Toaster } from "./components/ui/toaster";
import { TooltipProvider } from "./components/ui/tooltip";
import { applyTheme } from "./lib/theme";
import "./styles.css";

applyTheme();
// Native apps don't show a browser context menu.
window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement;
  if (!t.closest("input, textarea, [data-selectable]")) e.preventDefault();
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {/* Not hoverable: a tooltip that stays open while the pointer crosses towards it blocks its neighbour's. */}
    <TooltipProvider delayDuration={400} disableHoverableContent>
      <CrashScreen>
        <App />
      </CrashScreen>
      {/* Top right, under the header: the export controls sit in the bottom-right corner. */}
      <Toaster position="top-right" offset={{ top: 56, right: 16 }} />
    </TooltipProvider>
  </React.StrictMode>,
);
