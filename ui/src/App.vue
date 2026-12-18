<script setup lang="ts">
import { computed, ref, onMounted, watch } from 'vue'
import { Monitor, Boxes, Smile, Sun, Activity, Radio, Save, Power, Plus, Eye, EyeOff, FolderOpen, RefreshCw, X, Box, Check } from 'lucide-vue-next'
import { init, send, state } from './useBridge'
import { Gauge } from 'lucide-vue-next'
import VideoTab from './components/VideoTab.vue'
import WindowTab from './components/WindowTab.vue'
import AvatarTab from './components/AvatarTab.vue'
import LightingTab from './components/LightingTab.vue'
import PhysicsTab from './components/PhysicsTab.vue'
import TrackingTab from './components/TrackingTab.vue'

const nav=[
  {name:'舞台',icon:Monitor,panel:WindowTab},
  {name:'模型库',icon:Boxes,panel:null},
  {name:'表情与动作',icon:Smile,panel:AvatarTab},
  {name:'渲染设置',icon:Gauge,panel:VideoTab},
  {name:'光照',icon:Sun,panel:LightingTab},
  {name:'物理',icon:Activity,panel:PhysicsTab},
  {name:'外部控制',icon:Radio,panel:TrackingTab},
]
const tab=ref(1)
const current=computed(()=>state.catalog.find(m=>m.id===state.avatar?.id))
const body=ref<HTMLElement>()
watch(()=>state.avatar?.id,id=>{if(id)tab.value=0})
watch(tab,()=>body.value?.scrollTo(0,0))
onMounted(init)
</script>
<template>
<aside>
  <div class="brand"><img src="./logo.png" alt="">LumaStage</div>
  <nav>
    <button v-for="(item,i) in nav" :key="i" :disabled="!state.avatar&&i!==1&&i!==6" :class="{selected:tab===i}" @click="tab=i">
      <component :is="item.icon"/>{{item.name}}
    </button>
  </nav>
  <div class="foot">
    <button :disabled="!state.avatar" @click="send('save')"><Save/>保存预设</button>
    <button @click="send('quit')"><Power/>退出程序</button>
  </div>
</aside>
<main>
  <header class="top">
    <h1>{{nav[tab].name}}</h1>
    <div class="wrap" v-if="tab===1">
      <button title="刷新模型库" @click="send('refresh')"><RefreshCw/></button>
      <button title="打开用户模型目录" @click="send('models')"><FolderOpen/></button>
      <button class="primary" :disabled="state.loading" @click="send('import')"><Plus/>导入模型</button>
    </div>
    <button v-else-if="state.avatar" @click="send('visibility')"><component :is="state.visible?EyeOff:Eye"/>{{state.visible?'隐藏模型':'显示模型'}}</button>
  </header>
  <div class="notice" v-if="state.loading||state.notice">
    {{state.loading?'正在加载模型…':state.notice}}
    <button v-if="!state.loading" class="link" @click="send('dismiss')"><X/></button>
  </div>
  <div class="body" ref="body">
    <template v-if="tab===1">
      <div class="library">
        <button class="entry" :class="{active:m.id===state.avatar?.id}" v-for="m in state.catalog" :key="m.id" :disabled="state.loading" @click="send('switch',{id:m.id}); if (state.avatar) tab=0">
          <img v-if="m.preview" :src="'data:image/png;base64,'+m.preview" alt=""><div v-else class="placeholder"><Box/></div>
          <b>{{m.name}}</b><small>{{m.author||m.id}} · v{{m.version}}</small>
          <span v-if="m.id===state.avatar?.id"><Check/>使用中</span>
        </button>
        <button class="entry add" :disabled="state.loading" @click="send('import')"><Plus/>导入 .avatar 模型包</button>
      </div>
      <p>可以将模型包直接拖到舞台窗口。每个模型独立保存镜头、灯光和部件设置。</p>
    </template>
    <template v-else>
      <header class="identity" v-if="tab===0 && state.avatar">
        <img v-if="current?.preview" :src="'data:image/png;base64,'+current.preview" alt=""><Box v-else/>
        <div><b>{{state.avatar.name}}</b><small>{{state.preset?.win_w}} × {{state.preset?.win_h}} px · {{state.avatar.meshes}} 个图元</small></div>
        <button class="link" @click="tab=1">切换模型</button>
      </header>
      <component @video="tab=3" :is="nav[tab].panel" v-if="state.preset||tab===6"/>
    </template>
  </div>
  <footer><span><i :class="{live:state.visible}"></i>{{state.visible?state.fps+' FPS':state.avatar?'舞台已隐藏':'未加载模型'}}</span>
    <span v-if="state.preset?.presentation">舞台已锁定 · 右键托盘图标可解锁</span>
    <span v-else>双击模型打开控制台 · 关闭控制台后驻留托盘</span>
  </footer>
</main>
</template>
