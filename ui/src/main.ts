import { createApp } from "vue";
import { createPinia } from "pinia";
import { PiniaColada } from "@pinia/colada";
import "./style.css";
import App from "./App.vue";
import { router } from "./router";
import { piniaColadaOptions } from "./queries/options";
import { fetchBootstrapStatus } from "./services/bootstrap.api";
import { startErrorReporting } from "./utils/error-reporting";

const app = createApp(App)
  .use(createPinia())
  .use(PiniaColada, piniaColadaOptions)
  .use(router);
app.mount("#app");

// The app mounts first so a slow status request never holds the page back.
// If the request fails, the UI runs without reporting; the auth store asks
// again and shows its own error.
fetchBootstrapStatus().then(
  (status) => {
    if (status.errorReporting) {
      startErrorReporting(app, router, status.errorReporting);
    }
  },
  () => undefined,
);
