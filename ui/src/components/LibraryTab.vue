<script setup lang="ts">
import { computed, ref } from 'vue'
import { Search, Check, Box, FolderOpen, RefreshCw, Plus, X, Boxes } from 'lucide-vue-next'
import { send, state } from '../useBridge'
const keyword=ref('')
const views=[['all','全部'],['bust','胸像取景'],['full_body','全身取景'],['first_person','支持第一视角']] as const
const props=defineProps<{fromGlasses?:boolean}>()
const view=ref<typeof views[number][0]>(props.fromGlasses?'first_person':'all')
const entries=computed(()=>state.catalog.filter(m=>
  (view.value==='all' || m[view.value]) &&
  [m.name,m.author].some(name=>name.toLowerCase().includes(keyword.value.trim().toLowerCase()))))
</script>
<template>
<header class="library-tools">
  <label class="search"><Search/><input aria-label="搜索角色" v-model="keyword" placeholder="搜索角色或作者"/>
    <button v-if="keyword" class="link" aria-label="清空搜索" @click="keyword=''"><X/></button>
  </label>
  <button class="icon" title="刷新角色库" aria-label="刷新角色库" @click="send('refresh')"><RefreshCw/></button>
  <button class="icon" title="打开角色文件夹" aria-label="打开角色文件夹" @click="send('models')"><FolderOpen/></button>
  <button class="primary" :disabled="state.loading" @click="send('import')"><Plus/>导入角色</button>
</header>
<header class="library-filter" v-if="state.catalog.length">
  <div class="group">
    <button v-for="[id,label] in views" :key="id" :aria-pressed="view===id" :class="{active:view===id}" @click="view=id">{{label}}</button>
  </div>
  <small>{{entries.length}} 个角色</small>
</header>
<div class="library" v-if="entries.length">
  <button class="entry" :class="{active:m.id===state.avatar?.id}" v-for="m in entries" :key="m.id"
    :disabled="state.loading" :aria-pressed="m.id===state.avatar?.id" @click="send('switch',{id:m.id})">
    <img v-if="m.preview" :src="'data:image/png;base64,'+m.preview" alt=""><div v-else class="placeholder"><Box/></div>
    <span class="title">
      <b :title="m.name">{{m.name}}</b>
      <span class="used" v-if="m.id===state.avatar?.id"><Check/>使用中</span>
    </span>
    <small>
      <span v-if="m.bust || m.full_body">{{m.bust && m.full_body ? '胸像和全身' : m.bust ? '胸像' : '全身'}}</span>
      <span v-if="m.author" :title="m.author">{{m.author}}</span>
    </small>
  </button>
</div>
<div v-else-if="!state.loading" class="empty">
  <Boxes/>
  <h2>{{state.catalog.length?'没有找到匹配的角色':'添加你的第一个角色'}}</h2>
  <p v-if="!state.catalog.length">选择角色文件，或把它拖到这个窗口。</p>
  <button v-else class="link" @click="view='all';keyword=''">显示全部角色</button>
</div>
</template>
<style scoped>
.library-tools,.library-filter{gap:8px;margin-bottom:15px}
.library-filter{margin-bottom:12px}
.library-filter small{margin:0}
.search{display:flex;align-items:center;gap:8px;flex:1;min-width:0;height:35px;background:var(--well);border:1px solid #35444f;padding:0 11px;border-radius:8px;color:var(--muted)}
.search:focus-within{border-color:var(--accent)}
input{flex:1;min-width:0;outline:none;border:0;background:none;color:var(--ink)}
input::placeholder{color:#91a3af}
.library{display:grid;grid-template-columns:repeat(auto-fill,minmax(min(100%,184px),1fr));gap:13px;padding:2px}
.entry{position:relative;min-width:0;flex-direction:column;align-items:stretch;justify-content:flex-start;gap:0;background:var(--surface);padding:7px 7px 13px;text-align:left;border-radius:13px}
.entry b,.entry small{padding:0 5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.entry .title{display:flex;align-items:center;justify-content:space-between}
.entry b{font-size:14px;min-width:0}
.entry small{display:flex;gap:9px;align-items:center}
.entry small span+span{border-left:1px solid #48575e;padding-left:9px;overflow:hidden;text-overflow:ellipsis}
.entry img,.placeholder{width:100%;aspect-ratio:1;display:grid;place-items:center;border-radius:8px;object-fit:cover;background:var(--well);margin-bottom:12px}
.entry .used{flex:none;margin-right:3px;padding:2px 3px;border-radius:6px;display:flex;align-items:center;gap:4px;font-size:11px}
.used svg{width:13px}
.empty{display:grid;justify-items:center;align-content:center;min-height:260px;gap:9px}
.empty svg,.placeholder svg{height:32px;width:32px;color:var(--muted)}
@media(max-width:800px){.library-filter .group button{padding-inline:9px}.library{grid-template-columns:repeat(3,minmax(0,1fr));gap:10px}.entry b{font-size:13px}.entry .used{padding:0;gap:2px}}
</style>
