<script setup lang="ts">
import {state,set,send} from '../useBridge'
import Dial from './Dial.vue'
</script>
<template>
<section>
<header><h2>本机输入</h2><small>127.0.0.1</small></header>
<p>{{state.tracker_status}}</p>
<p class="error" v-for="error in state.errors" :key="error">{{error}}</p>
<div class="endpoint" v-for="[proto,port,note] in [['UDP','11574','每个数据报一帧 JSON'],['TCP','11574','每行一帧 JSON，以换行符结尾'],['VMC','39539','OSC · 头部旋转与表情权重']]" :key="proto">
  <b>{{proto}}</b><code>{{port}}</code><span>{{note}}</span>
</div>
</section>
<section v-if="state.preset">
<header><h2>实时姿态</h2><button class="link" @click="send('calibrate')">校准当前朝向</button></header>
<Dial label="平滑强度" :min="0.25" :max="4" :step="0.05" :value="state.preset.tracking_smoothing" @change="set('tracking_smoothing',$event)"/>
<p>发送 UTF-8 编码的 JSON。连续 2 秒没有姿态数据时恢复自动动作。</p>
<pre>{"yaw":0.2,"jaw_open":0.5,"smile":0.8}</pre>
</section>
</template>
