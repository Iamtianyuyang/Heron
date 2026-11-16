import React from "react";
import ReactDOM from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ConfigProvider } from "antd";
import zhCN from "antd/locale/zh_CN";
import { HashRouter } from "react-router-dom";

import "katex/dist/katex.min.css";

import App from "@/app/app";
import { themeTokens, themeVariables } from "@/config/theme";
import "@/app/styles.css";

for (const [name, value] of Object.entries(themeVariables)) {
  document.documentElement.style.setProperty(name, value);
}

const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: false, refetchOnWindowFocus: false },
  },
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ConfigProvider
      locale={zhCN}
      theme={{ token: themeTokens }}
    >
      <QueryClientProvider client={queryClient}>
        <HashRouter>
          <App />
        </HashRouter>
      </QueryClientProvider>
    </ConfigProvider>
  </React.StrictMode>,
);
