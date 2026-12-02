import React from "react";
import { createRoot } from "react-dom/client";
import { AndandoApp } from "@andando/ui";
import "@andando/ui/styles.css";

if ("serviceWorker" in navigator && import.meta.env.PROD) {
  window.addEventListener("load", () => {
    void navigator.serviceWorker.register("/sw.js");
  });
}

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <React.StrictMode>
      <AndandoApp
        defaultLocalUrl={
          import.meta.env.VITE_ANDANDO_API_URL ?? "http://127.0.0.1:4747"
        }
      />
    </React.StrictMode>
  );
}
