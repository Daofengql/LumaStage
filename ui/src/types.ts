type Item = { id:string, label:string }
export type Entry = { id:string, bust:boolean, full_body:boolean, first_person:boolean, name:string, author:string, version:string, preview:string }
export type Preset = {
  cam_target:number[], cam_yaw:number, cam_pitch:number, cam_distance:number,
  fps_limit:number, resolution:{mode:'window'}|{mode:'scale',percent:number}|{mode:'fixed',width:number,height:number},
  body_source:'auto'|'camera'|'device'|'off', pet_mode:boolean,
  bg_mode:string, presentation:boolean, always_on_top:boolean, smart_click_through:boolean,
  active_expr_id:string|null, toggle_states:Record<string,boolean>, idle_enabled:boolean, idle_motion:number, relax_hands:boolean, cursor_follow:boolean,
  orthographic:boolean, ortho_height:number,
  blink_rate:number, blink_ms:number, blink_jitter:number,
  physics_enabled:boolean, win_w:number, win_h:number, cam_fov:number,
  key_intensity:number, fill_intensity:number, rim_intensity:number, ibl_intensity:number,
  emission_mult:number, bloom_strength:number, bloom_threshold:number, exposure:number,
  wind_strength:number, tracking_smoothing:number
}
type Capabilities = {
  first_person:boolean, blink:boolean, follow_cursor:boolean, idle:boolean, idle_stance:boolean, idle_arms:boolean, relax_arms:boolean, idle_fingers:boolean, face:boolean, body:boolean,
  lean:boolean, arms:boolean, wrists:boolean, fingers:boolean, palm_rotation:boolean, arm_ik:boolean, face_hand:boolean,
  legs:boolean, position:boolean, sway:boolean, emission:boolean
}
type Avatar = {
  name:string, id:string, capabilities:Capabilities,
  pet:{tap_action:string|null,idle_actions:string[],interval_s:number},
  views:{bust:string|null,full_body:string|null,pet:string|null},
  actions:Item[], expressions:Item[], toggles:Item[],
  cameras:(Item & {target:number[],yaw:number,pitch:number,distance:number,fov_y_deg:number})[]
}
export type Wearer=Record<'height'|'ankle_height'|'depth_percent'|'eye_height'|'shoulder_height'|'hip_height'|'shoulder_width'|'hip_width'|'upper_arm'|'forearm'|'thigh'|'shin'|'eye_forward'|'eye_rise',number>
type GlassesState={
  display:string|null, screens:{key:string,label:string}[], signal:'rotation'|'position'|'none',
  calibration:{body:Wearer,lens:{diagonal_deg:number,right_deg:number,up_deg:number}},
  revision:number,message:string,save_failed:boolean,invalid:boolean,can_measure:boolean,shortcut:boolean,
  measured:{eyes:boolean,hands:boolean,feet:boolean}
}
export type AppState = {
  glasses?:GlassesState,
  body_input?:{source:string,joints:number,hands:number,segments:number,root:boolean}|null, active_action?:string|null,
  centerReply?:{ok:boolean}, pending_change?:'switch'|'quit'|null, preset_dirty?:boolean, saved_at?:number, save_error?:string, save_revision?:number,
  previewOpen?:boolean, render_size:[number,number], catalog:Entry[], loading:boolean, notice:string,
  visible:boolean, fps:number, device_face?:boolean, connection_issue?:boolean,
  avatar?:Avatar, preset?:Preset
}
