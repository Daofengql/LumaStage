<script setup lang="ts">
import { Play, Square } from 'lucide-vue-next'
import { state, send } from '../useBridge'
</script>
<template>
<div class="wrap">
  <button v-for="clip in state.avatar?.actions" :key="clip.id"
    :class="{active:clip.id===state.active_action}" @click="send('action',{id:clip.id})">
    <Play/>{{clip.label}}
  </button>
  <button v-if="state.active_action" class="link" @click="send('action')"><Square/>停止动作</button>
</div>
</template>
<style scoped>
svg{width:13px;height:13px}
button.active svg{fill:currentColor}
</style>
