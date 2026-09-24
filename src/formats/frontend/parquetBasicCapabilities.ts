import { createElement, Fragment } from "react";
import { normalizeOverview } from "../../api/decode";
import {
  PARQUET_BASIC_PRIVATE_KEY,
  PARQUET_BASIC_PROVIDER_ID,
  parquetBasicFrontendModule,
} from "./parquetBasic";
import { ParquetBasicOpenLoadingStatus } from "../../components/parquet/ParquetBasicOpenLoadingStatus";
import type { ParquetPluginCapabilities } from "./pluginCapabilities";

export const parquetBasicCapabilities = Object.freeze({
  open: {
    decode: normalizeOverview,
    renderLoading: ParquetBasicOpenLoadingStatus,
    render(input) {
      const render = parquetBasicFrontendModule.renderFile;
      if (!render) throw new Error("Parquet File renderer is missing");
      const content = render(input);
      if (input.route.kind !== "parquetFile" || input.route.page.page !== "overview") return content;
      return createElement(Fragment, null,
        createElement("button", { type: "button", onClick: () => input.onNavigate({
          root: "file", file: { kind: "parquetFile", page: {
            page: "plugin", providerId: PARQUET_BASIC_PROVIDER_ID,
            key: PARQUET_BASIC_PRIVATE_KEY,
          } },
        }) }, "Open proof"),
        content,
      );
    },
  },
} satisfies ParquetPluginCapabilities);
