import '@fontsource/instrument-sans/latin-500.css';
import '@fontsource/instrument-sans/latin-600.css';
import '@fontsource/instrument-sans/latin-700.css';
import '@fontsource/schibsted-grotesk/latin-400.css';
import '@fontsource/schibsted-grotesk/latin-500.css';
import '@fontsource/schibsted-grotesk/latin-600.css';
import '@fontsource/schibsted-grotesk/latin-700.css';
import '@fontsource/martian-mono/latin-400.css';
import '@fontsource/martian-mono/latin-500.css';
import '@fontsource/martian-mono/latin-600.css';
import './styles/tokens.css';
import './styles/base.css';
import { mount } from 'svelte';
import { settings } from './lib/settings/settings.svelte';
import App from './App.svelte';

// Apply the theme before the first paint so a light-theme user never sees a dark flash.
settings.applyTheme();

// `pnpm dev` + `?mock`: a fake backend for working on the UI in a plain browser. Dropped from builds.
const mock = import.meta.env.DEV && new URLSearchParams(location.search).has('mock') ? await import('./dev/mock') : null;
mock?.install();
mount(App, { target: document.getElementById('app')! });
void mock?.openDemo();
