const tracks = [], events = [], workers = []
window.adv={tracks,events,workers}
const log = (...args)=>events.push([Math.round(performance.now()),...args])
const original=window.Worker
window.Worker=class extends original{
 constructor(...args){
  super(...args)
  if(!String(args[0]).includes('worker.js'))return
  const id=workers.push(this)
  this.addEventListener('message',({data:d})=>{
   if(['started','error','closed','persist','menu'].includes(d.type)) log(d.type,id,d.message||d.path,d.bytes?.length)
  })
 }
 terminate(){log('terminate',workers.indexOf(this)+1);super.terminate()}
}
const connect=AudioNode.prototype.connect
AudioNode.prototype.connect=function(...args){
 if(this instanceof AudioWorkletNode && !this.advProbe){
  const tap=this.context.createAnalyser()
  tap.fftSize=2048
  connect.call(this,tap)
  this.advProbe=true
  const t={tap,ctx:this.context,id:tracks.length+1,peak:0,on:false}
  tracks.push(t)
  t.ctx.addEventListener('statechange',()=>log(t.ctx.state,t.id, t.ctx.currentTime))
 }
 return connect.apply(this,args)
}
const tmp=document.createElement('canvas')
tmp.width=tmp.height=1
const ctx=tmp.getContext('2d',{willReadFrequently:true})
ctx.imageSmoothingEnabled=false
const buffer=new Float32Array(2048)
let last=''
function tick(){
 requestAnimationFrame(tick)
 const el=document.querySelector('#screen')
 if(!el||document.querySelector('#stage').hidden){last='';return}
 const t=tracks.at(-1)
 if(t&&t.ctx.state==='running'){
  t.tap.getFloatTimeDomainData(buffer)
  let peak=0
  for(let i=0;i<buffer.length;i++)peak=Math.max(peak,Math.abs(buffer[i]))
  t.peak=Math.max(t.peak,peak)
  if(peak>.04&&!t.on)log('pulse',t.id,peak)
  t.on=peak>.04
 }
 if(!el.width||!el.height)return
 ctx.drawImage(el,Math.floor(el.width/2),Math.floor(el.height/2),1,1,0,0,1,1)
 const [r,g,b]=ctx.getImageData(0,0,1,1).data
 const color=r===64&&b===192?'A':r===192&&b===64?'B':r>180&&g<70&&b<70?'red':g>90&&r<70&&b<70?'green':b>180&&r<70&&g<70?'blue':'other'
 if(last!==color){last=color;log('frame',workers.length,color,r,g,b)}
}
requestAnimationFrame(tick)
