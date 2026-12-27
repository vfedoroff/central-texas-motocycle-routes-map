import { render } from 'preact';
import '../vendor/maplibre/maplibre-gl.css';
import './style.css';
import { App } from './App';

document.getElementById('startup-status')?.remove();
render(<App />, document.body);
