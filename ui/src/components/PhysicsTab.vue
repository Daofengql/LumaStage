<script setup lang="ts">
import { Wind, RotateCcw } from 'lucide-vue-next'
import { state, set, send } from '../useBridge'
import Dial from './Dial.vue'
import Switch from './Switch.vue'
</script>
<template>
<section v-if="state.preset">
  <header><h2><Wind/>摆动效果</h2>
    <button v-if="state.preset.physics_enabled" class="link" @click="send('reset_physics')"><RotateCcw/>让摆动复位</button>
  </header>
  <Switch label="随动作摆动" :value="state.preset.physics_enabled" @change="set('physics_enabled',$event)"/>
  <Dial v-if="state.preset.physics_enabled" label="风力" :min="0" :max="3" :step="0.05"
    :value="state.preset.wind_strength" @change="set('wind_strength',$event)"/>
</section>
</template>
