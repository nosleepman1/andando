import React from "react";
import { createRoot } from "react-dom/client";
import { AndandoApp } from "@andando/ui";
import "@andando/ui/styles.css";

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <React.StrictMode>
      <AndandoApp defaultLocalUrl="http://127.0.0.1:4747" />
    </React.StrictMode>
  );
}
