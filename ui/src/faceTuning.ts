export const groups = {
  '头部': { yaw:'转头', pitch:'抬头低头', roll:'侧倾' },
  '上半身': { body_roll:'身体侧倾', body_yaw:'身体转向' },
  '眼睛': { eye_blink_l:'左眼闭合', eye_blink_r:'右眼闭合', gaze_x:'水平视线', gaze_y:'垂直视线' },
  '眉毛': { brow_up_l:'左眉上抬', brow_up_r:'右眉上抬', brow_angry_l:'左眉下压', brow_angry_r:'右眉下压' },
  '嘴鼻': { jaw_open:'张嘴', smile:'微笑', snarl:'皱鼻' },
}
export const labels = { ...groups.头部, ...groups.上半身, ...groups.眼睛, ...groups.眉毛, ...groups.嘴鼻 }
export type Key = keyof typeof labels
export type Values = Record<Key, number>
export const keys = Object.keys(labels) as Key[]
export const angle = (key: Key) => key in groups.头部 || key in groups.上半身
export const signed = (key: Key) => angle(key) || key.startsWith('gaze')
export const limit = (key: Key) => key==='body_yaw' ? .6 : angle(key) ? (key === 'yaw' ? 0.65 : 0.45) : 1
export const unit = (key:Key) => angle(key) ? '°' : '%'
export const scale = (key:Key) => angle(key) ? 180 / Math.PI : 100
export const format = (key:Key, n:number) => Math.round(n * scale(key)) + unit(key)
const clamp = (n:number, lo:number, hi:number) => Math.max(lo, Math.min(hi, n))
function channels<T>(create:(key:Key)=>T) {
  return Object.fromEntries(keys.map(k=>[k,create(k)])) as Record<Key,T>
}
export function defaults(key: Key) {
  return { min:signed(key) ? -limit(key) : 0, max:limit(key), gain:key==='body_yaw' ? .7 : 1,
    dead:key==='body_yaw' ? .12 : key in groups.上半身 ? .05 : 0,
    smooth:key==='body_yaw' ? 180 : key==='body_roll' ? 90 : 0, enabled:true, invert:false }
}
export function freshProfile() {
  return { version:1, tuning:channels(defaults), neutral:channels(()=>0), syncEyes:false, syncBrows:false }
}
export type Profile = ReturnType<typeof freshProfile>
export const storageKey = 'lumastage.face.v1'
export const backupKey = storageKey + '.backup'

export function parseProfile(text:string): Profile {
  const data = JSON.parse(text)
  const result = freshProfile()
  if (data.version !== 1 || typeof data.syncEyes !== 'boolean' || typeof data.syncBrows !== 'boolean')
    throw Error('面捕配置版本无效')
  result.syncEyes = data.syncEyes
  result.syncBrows = data.syncBrows
  for (const k of keys) {
    // Profiles saved before torso tracking lack both new channels.
    if (k in groups.上半身 && !(k in data.tuning) && !(k in data.neutral)) continue
    const p = data.tuning[k], n = data.neutral[k]
    const range = angle(k) ? Math.PI/2 : 1
    if (![n,p.min,p.max,p.gain,p.dead,p.smooth].every(Number.isFinite)
      || Math.abs(n) > (angle(k) ? Math.PI : 1) || (!signed(k) && n < 0)
      || p.min < -range || p.max > range || p.max <= p.min
      || (signed(k) ? p.min >= 0 || p.max <= 0 : p.min < 0)
      || p.gain < 0 || p.gain > 3 || p.dead < 0 || p.dead > .5 || p.smooth < 0 || p.smooth > 500
      || typeof p.enabled !== 'boolean' || typeof p.invert !== 'boolean') throw Error('无效通道 ' + k)
    result.neutral[k] = n
    result.tuning[k] = p
  }
  return result
}

export function loadProfile() {
  try {
    const stored = localStorage.getItem(storageKey)
    if (stored) return parseProfile(stored)
  } catch { /* Defaults keep tracking usable with unavailable or invalid storage. */ }
  return freshProfile()
}

// Signed bounds are offsets around the captured center. Expression bounds are absolute.
export function mapValue(k: Key, raw: number, profile:Profile) {
  const t = profile.tuning[k]
  if (!t.enabled) return 0
  const zero = profile.neutral[k]
  let value: number
  if (signed(k)) {
    let delta = raw - zero
    if (angle(k)) delta = Math.atan2(Math.sin(delta), Math.cos(delta))
    value = delta / (delta < 0 ? -t.min : t.max)
  } else {
    const low = Math.max(t.min, zero)
    value = Math.max(0, raw-low) / Math.max(.001, t.max-low)
  }
  value = Math.sign(value) * clamp((Math.abs(value)-t.dead)/(1-t.dead)*t.gain, 0, 1)
  if (t.invert) value = signed(k) ? -value : 1-value
  return value * limit(k)
}

export class CameraFilter {
  previous?: Values
  time = 0
  process(raw:Values, profile:Profile, now:number) {
    const dt = now - this.time
    this.time = now
    const out = channels(k => {
      const value = mapValue(k, raw[k], profile)
      const t = profile.tuning[k]
      if (!this.previous || !t.enabled || !t.smooth || dt > 250 || dt <= 0) return value
      return value + (this.previous[k]-value) * Math.exp(-dt/t.smooth)
    })
    this.previous = {...out}
    if (profile.syncEyes) out.eye_blink_r = out.eye_blink_l
    if (profile.syncBrows) {
      out.brow_up_r = out.brow_up_l
      out.brow_angry_r = out.brow_angry_l
    }
    return out
  }
}

export function rigFrame(output:Values) {
  const {brow_up_l,brow_up_r,brow_angry_l,brow_angry_r,...rest} = output
  return {...rest, conf:1, brow_up:(brow_up_l+brow_up_r)/2, brow_angry:(brow_angry_l+brow_angry_r)/2,
    brow_sides:[brow_up_l,brow_up_r,brow_angry_l,brow_angry_r]}
}

export class NeutralSample {
  start = 0
  last = 0
  count = 0
  sum = channels(()=>0)
  bodyCount = 0
  get bodyCalibrated() { return this.bodyCount >= 6 && this.bodyCount*2 >= this.count }
  add(raw:Values, now:number, hasShoulders=true, previous=raw) {
    if (!this.count) this.start = now
    if (this.count && now - this.last > 300) throw Error('请保持正脸后重试。')
    this.last = now
    if (hasShoulders) this.bodyCount++
    for (const k of keys) {
      if (!hasShoulders && k in groups.上半身) continue
      if (!Number.isFinite(raw[k])) throw Error('无法识别，请重试。')
      this.sum[k] += raw[k]
    }
    this.count++
    if (now-this.start < 1000) return
    if (this.count < 8) throw Error('请稍等片刻，再试一次。')
    return channels(k=>k in groups.上半身
      ? (this.bodyCalibrated ? this.sum[k]/this.bodyCount : previous[k])
      : this.sum[k]/this.count)
  }
}
