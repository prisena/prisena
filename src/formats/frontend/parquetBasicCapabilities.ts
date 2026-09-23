import { normalizeOverview } from "../../api/decode";
import { parquetBasicFrontendModule } from "./parquetBasic";
import { ParquetBasicOpenLoadingStatus } from "../../components/parquet/ParquetBasicOpenLoadingStatus";
import type { ParquetPluginCapabilities } from "./pluginCapabilities";

export const parquetBasicCapabilities = Object.freeze({
  open: {
    decode: normalizeOverview,
    renderLoading: ParquetBasicOpenLoadingStatus,
    render(input) {
      const render = parquetBasicFrontendModule.renderFile;
      if (!render) throw new Error("Parquet File renderer is missing");
      return render(input);
    },
  },
} satisfies ParquetPluginCapabilities);
