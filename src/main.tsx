import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { CopyContextMenu } from "./CopyContextMenu";
import "./index.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
    <CopyContextMenu />
  </StrictMode>,
);
