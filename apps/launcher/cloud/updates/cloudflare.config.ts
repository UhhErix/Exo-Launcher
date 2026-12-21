import { bindings, defineConfig } from "cf/config";

export default defineConfig({
	worker: {
		name: "exo-updates",
		compatibilityDate: "2026-11-18",
		entrypoint: "src/worker.js",
		workersDev: true,
		previewUrls: false,
		observability: {
			enabled: false,
		},
		env: {
			SIGNAL: bindings.analyticsEngineDataset({
				name: "exo_signal",
			}),
			MIRROR: bindings.r2({
				name: "replace-with-bucket-name",
			}),
		},
	},
});
