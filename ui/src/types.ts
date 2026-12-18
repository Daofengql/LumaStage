type Item = { id:string, label:string }
export type Entry = { id:string, name:string, author:string, version:string, preview:string }
export type Preset = {
  fps_limit:number, resolution:{mode:'window'}|{mode:'scale',percent:number}|{mode:'fixed',width:number,height:number},
  bg_mode:string, presentation:boolean, always_on_top:boolean, smart_click_through:boolean,
  active_expr_id:string|null, toggle_states:Record<string,boolean>, idle_enabled:boolean, cursor_follow:boolean,
  orthographic:boolean, ortho_height:number,
  blink_rate:number, blink_ms:number, blink_jitter:number,
  physics_enabled:boolean, win_w:number, win_h:number, cam_fov:number,
  key_intensity:number, fill_intensity:number, rim_intensity:number, ibl_intensity:number,
  emission_mult:number, bloom_strength:number, bloom_threshold:number, exposure:number,
  wind_strength:number, tracking_smoothing:number
}
export type AppState = {
  render_size:[number,number], catalog:Entry[], loading:boolean, notice:string, visible:boolean, fps:number, tracker_status:string, errors:string[],
  avatar?:{ name:string, id:string, expressions:Item[], toggles:Item[], cameras:Item[], stats:number[], meshes:number },
  preset?:Preset
}
