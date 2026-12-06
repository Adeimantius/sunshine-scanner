import { render } from "preact";
import "@fontsource/atkinson-hyperlegible-next/latin-400.css";
import "@fontsource/atkinson-hyperlegible-next/latin-700.css";
import "@fontsource/newsreader/latin-500.css";
import "./styles.css";
import "./market.css";
import "./sources.css";
import "./compare.css";
import { App } from "./App";

const root = document.getElementById("app");
if (!root) throw new Error("The page is missing its #app element.");
render(<App />, root);
