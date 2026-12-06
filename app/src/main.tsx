import { render } from "preact";
import "@fontsource/atkinson-hyperlegible-next/latin-400.css";
import "@fontsource/atkinson-hyperlegible-next/latin-700.css";
import "@fontsource/newsreader/latin-500.css";
import "./styles.css";
import "./market.css";
import "./sources.css";
import "./compare.css";
import "./trend.css";
import "./properties.css";
import { App } from "./App";
import { applyTheme, storedTheme } from "./theme";

const root = document.getElementById("app");
if (!root) throw new Error("The page is missing its #app element.");
// Paint in the last theme used on this device straight away; the profile's saved choice replaces it
// once the preferences have loaded.
applyTheme(storedTheme());
render(<App />, root);
