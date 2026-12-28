import { getCurrentWindow } from "@tauri-apps/api/window";
import { mount } from "svelte";
import App from "./App.svelte";
import Bar from "./Bar.svelte";
import "./style.css";

const component = getCurrentWindow().label === "bar" ? Bar : App;
export default mount(component, { target: document.body });
