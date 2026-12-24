import "@fontsource-variable/geist";
import "@fontsource-variable/jetbrains-mono";
import { StrictMode } from "react";
import { createRoot, type Root } from "react-dom/client";
import "./index.css";
import { App } from "./App";

const elem = document.getElementById("root")!;
const app = (
  <StrictMode>
    <App />
  </StrictMode>
);

type HotData = { root?: Root };
const hot = import.meta.hot;
if (hot) {
  ((hot.data as HotData).root ??= createRoot(elem)).render(app);
} else {
  createRoot(elem).render(app);
}
