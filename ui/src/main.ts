import { createApp } from 'vue'
import App from './App.vue'
import FacePreview from './FacePreview.vue'
import './style.css'
const preview = new URLSearchParams(location.search).has('preview')
// Keep native editing commands in text inputs, without browser page commands on controls.
window.addEventListener('contextmenu',event=>{
  if (!(event.target instanceof Element && event.target.closest('input[type=text],input:not([type]),textarea,pre'))) {
    event.preventDefault()
  }
})
window.addEventListener('keydown',event=>{
  if (event.key==='F5' || (event.ctrlKey && (event.key.toLowerCase()==='r' || (preview && event.key.toLowerCase()==='s')))) {
    event.preventDefault()
  }
})
createApp(preview ? FacePreview : App).mount('#app')
