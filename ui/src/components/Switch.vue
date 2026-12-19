<script setup lang="ts">
defineProps<{label:string,value:boolean,hint?:string}>()
defineEmits<{change:[value:boolean]}>()
</script>
<template>
<button class="switch" role="switch" :aria-label="label" :aria-checked="value" @click="$emit('change',!value)">
  <span>{{label}}<small v-if="hint">{{hint}}</small></span><i :class="{on:value}"></i>
</button>
</template>
<style scoped>
.switch{padding:10px 0;width:100%;justify-content:space-between;text-align:left;background:none;border:0;min-height:44px}
.switch:hover:not(:disabled){background:none;color:var(--accent)}
i{flex:none;width:32px;height:18px;border-radius:14px;background:#46525b;transition:.16s}
i:after{content:'';display:block;width:12px;height:12px;margin:3px;background:#e3edee;border-radius:50%;transition:.16s}
i.on{background:var(--accent)}
i.on:after{transform:translateX(14px);background:#102523}
</style>
