import { createApp } from "vue";
import { createPinia } from "pinia";
import { PiniaColada } from "@pinia/colada";
import "./style.css";
import App from "./App.vue";
import { router } from "./router";
import { piniaColadaOptions } from "./queries/options";
import { fetchBootstrapStatus } from "./services/bootstrap.api";

const app = createApp(App)
  .use(createPinia())
  .use(PiniaColada, piniaColadaOptions)
  .use(router);
app.mount("#app");

// The app mounts first so a slow status request never holds the page back.
// If the request fails, the UI runs without reporting; the auth store asks
// again and shows its own error.
fetchBootstrapStatus().then(
  async (status) => {
    if (!status.errorReporting) return;
    // The Sentry SDK is most of the first bundle's weight, so it loads only
    // where reporting is on: builds from source and instances that turned
    // reporting off never download it. If the download fails, for example
    // because an upgrade replaced the file, the UI runs without reporting.
    const reporting = await import("./utils/error-reporting").catch(
      () => undefined,
    );
    reporting?.startErrorReporting(app, router, status.errorReporting);
  },
  () => undefined,
);
