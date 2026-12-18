<script setup lang="ts">
import Dial from './Dial.vue'
import { send,set,state } from '../useBridge'
const sliders = [
  { key: 'key_intensity', label: '主光强度', min: 0.2, max: 4.5, step: 0.05 },
  { key: 'fill_intensity', label: '辅光强度', min: 0.0, max: 2.0, step: 0.02 },
  { key: 'rim_intensity', label: '轮廓光', min: 0.0, max: 2.5, step: 0.05 },
  { key: 'ibl_intensity', label: '环境光 IBL', min: 0.1, max: 2.0, step: 0.02 },
  { key: 'emission_mult', label: '自发光倍率', min: 0.0, max: 2.0, step: 0.05 },
  { key: 'bloom_strength', label: 'Bloom 泛光', min: 0.0, max: 1.2, step: 0.02 },
  { key: 'bloom_threshold', label: 'Bloom 阈值', min: 0.6, max: 3.0, step: 0.05 },
  { key: 'exposure', label: '曝光', min: 0.5, max: 1.8, step: 0.02 },
] as const
</script>
<template>
<section v-if="state.preset">
  <header><h2>灯光与后期</h2><button class="link" @click="send('reset_lighting')">恢复默认</button></header>
  <Dial v-for="s in sliders" :key="s.key" :label="s.label" :min="s.min" :max="s.max" :step="s.step"
    :value="state.preset[s.key]" @change="set(s.key,$event)"/>
</section>
</template>
