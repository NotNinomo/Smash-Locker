import { mount } from 'svelte'
import '@fontsource-variable/sofia-sans'
import '@fontsource-variable/sofia-sans-extra-condensed/wght-italic.css'
import '@fontsource-variable/sofia-sans-extra-condensed'
import './app.css'
import App from './App.svelte'
export default mount(App, { target: document.getElementById('app')! })
