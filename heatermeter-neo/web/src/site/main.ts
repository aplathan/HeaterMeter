import { mount } from 'svelte'
import '../app.css'
import Site from './Site.svelte'

export default mount(Site, { target: document.getElementById('app')! })
