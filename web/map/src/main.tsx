import { render } from 'preact';
import '../vendor/maplibre/maplibre-gl.css';
import './style.css';
import { App } from './App';

document.getElementById('startup-status')?.remove();

const heroRoot = document.getElementById('hero-map-root');
if (heroRoot) {
  render(<App mode="hero" />, heroRoot);
} else {
  document.body.classList.add('map-page-body');
  const fullRoot = document.getElementById('map-app-root') ?? document.body;
  render(<App mode="full" />, fullRoot);
}
