import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  build: {
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("/node_modules/")) return "vendor";
          if (/\/components\/(CalendarView|UsageView|MailView|Protection)\.tsx$/.test(id))
            return "workspace-views";
        },
      },
    },
  },
  clearScreen: false,
  server: { host: "127.0.0.1", port: 1420, strictPort: true },
});
