import { render } from 'solid-js/web'
import 'animate.css/animate.min.css'
import '@/styles/layers.css'
import App from './App'
import { registerServiceWorker } from './pwa'
import { installRipple } from './lib/ripple'
import { ensureProviderRegistry } from './providers/adapters/registry'

installRipple()
void ensureProviderRegistry()
render(() => <App />, document.getElementById('app')!)
registerServiceWorker()
