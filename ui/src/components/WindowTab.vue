<script setup lang="ts">
import { computed } from 'vue'
import { LocateFixed, Maximize, RotateCcw, Move, LockKeyhole } from 'lucide-vue-next'
import Dial from './Dial.vue'
import Switch from './Switch.vue'
import { state, set, send } from '../useBridge'
const p=computed(()=>state.preset!)
const lens=computed(()=>12/Math.tan(p.value.cam_fov*Math.PI/360))
const colors=[['transparent','透明'],['studio','影棚'],['green','绿幕'],['blue','蓝幕']]
defineEmits<{video:[]}>()
</script>
<template>
<section>
  <header><h2>舞台模式</h2><div class="group">
    <button :class="{active:!p.presentation}" @click="set('presentation',false)"><Move/>编辑</button>
    <button :class="{active:p.presentation}" @click="set('presentation',true)"><LockKeyhole/>锁定</button>
  </div></header>
  <p>{{p.presentation?'整个舞台已穿透，鼠标可以点到模型后方。选择「编辑」或在托盘取消锁定。':'左键平移镜头 · 右键旋转 · 滚轮缩放'}}</p>
  <small v-if="!p.presentation">按住顶部工具栏最左侧的四向箭头拖动窗口。其余按钮依次为适配、复位、控制台和锁定。</small>
  <div class="row"><span>背景</span><div class="wrap">
    <button v-for="[id,label] in colors" :key="id" :class="{active:p.bg_mode===id}" @click="set('bg_mode',id)"><i :class="id"></i>{{label}}</button>
  </div></div>
</section>
<section>
  <header><h2>镜头</h2><div class="group">
    <button :class="{active:!p.orthographic}" @click="set('orthographic',false)">透视</button>
    <button :class="{active:p.orthographic}" @click="set('orthographic',true)">正交</button>
  </div></header>
  <Dial v-if="p.orthographic" label="可见高度" :value="p.ortho_height" :min="0.01" :max="10000" :step="0.01" log @change="set('ortho_height',$event)"/>
  <Dial v-else label="垂直视角" :value="p.cam_fov" :min="1" :max="150" :step="0.5" :digits="1" unit="°" @change="set('cam_fov',$event)"/>
  <small>{{p.orthographic?'高度以模型单位计，远近物体保持相同比例。':'按 24 mm 画幅高度换算，焦距约 '+lens.toFixed(1)+' mm。'}}编辑时按小键盘 5 切换投影。</small>
  <div class="row"><span>预设</span><div class="wrap">
    <button v-for="c in state.avatar?.cameras" :key="c.id" @click="send('camera',{id:c.id})">{{c.label}}</button>
    <button @click="send('camera',{id:'@fit'})"><Maximize/>适配</button>
    <button @click="send('camera')"><RotateCcw/>复位</button>
  </div></div>
</section>
<section>
  <header><h2>浮窗与采集</h2><button class="link" @click="send('center')"><LocateFixed/>窗口居中</button></header>
  <button class="link" @click="$emit('video')">渲染设置 · {{state.render_size.join(' × ')}} → {{p.win_w}} × {{p.win_h}} · {{p.fps_limit?p.fps_limit+' FPS':'无限帧率'}}</button>
  <Switch label="舞台置顶" hint="仅舞台保持在其他窗口上方，控制台正常切换" :value="p.always_on_top" @change="set('always_on_top',$event)"/>
  <Switch v-if="!p.presentation" label="透明区域穿透" hint="编辑时仅穿透透明背景，模型仍可拖动" :value="p.smart_click_through" @change="set('smart_click_through',$event)"/>
</section>
</template>
<style scoped>
i{width:13px;height:13px;border-radius:4px;box-shadow:inset 0 0 0 1px #ffffff20}
.transparent{background:repeating-conic-gradient(#56626a 0 25%,#cad6dc 0 50%) 0 0/8px 8px}
.studio{background:#10131b}.green{background:#41e177}.blue{background:#4c77fa}
</style>
