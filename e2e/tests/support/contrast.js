// Convert computed colors (including Tailwind's OKLCH) to sRGB in the browser.
const ctx = document.createElement('canvas').getContext('2d', {willReadFrequently:true});
const cache = new Map();
function rgba(color) {
  if (!cache.has(color)) {
    ctx.clearRect(0,0,1,1);
    ctx.fillStyle = color;
    ctx.fillRect(0,0,1,1);
    cache.set(color, Array.from(ctx.getImageData(0,0,1,1).data, v=>v/255));
  }
  return cache.get(color);
}
function composite(fg,bg) {
  return bg.map((c,i)=>fg[i]*fg[3]+c*(1-fg[3]));
}
function background(el) {
  if (!el) return [1,1,1];
  const color = rgba(getComputedStyle(el).backgroundColor);
  return color[3]===1 ? color.slice(0,3) : composite(color,background(el.parentElement));
}
function light(rgb) {
  const [r,g,b] = rgb.map(c=>c<=0.04045 ? c/12.92 : ((c+0.055)/1.055)**2.4);
  return r*0.2126+g*0.7152+b*0.0722+0.05;
}
// ECharts draws label backgrounds as SVG paths, separate from their text.
const pills = [...document.querySelectorAll('#flow svg path[stroke],#flow svg rect[stroke]')]
  .filter(node=>['#71829a','#8398b9'].includes(node.getAttribute('stroke')));
let labels = 0;
const failures = [];
let min = 22, checked = 0;
for (const el of document.querySelectorAll('#view *')) {
  if (!el.getClientRects().length || getComputedStyle(el).visibility!=='visible') continue;
  const placeholder = el.matches('input:placeholder-shown');
  if (!placeholder && !el.matches('select') && !Array.from(el.childNodes).some(n=>n.nodeType===3 && n.textContent.trim())) continue;
  const style = getComputedStyle(el,placeholder?'::placeholder':null);
  let bg = background(el);
  if (el.matches('#flow svg text')) {
    const rect=el.getBoundingClientRect();
    const x=rect.left+rect.width/2, y=rect.top+rect.height/2;
    const pill=pills.find(node=>{
      const box=node.getBoundingClientRect();
      return x>=box.left && x<=box.right && y>=box.top && y<=box.bottom;
    });
    if(pill){
      labels++;
      const paint=getComputedStyle(pill);
      bg=composite(rgba(paint.fill),bg);
      const outline=light(composite(rgba(paint.stroke),bg))/light(bg);
      if(Math.max(outline,1/outline)<3) failures.push(['pill outline',paint.stroke]);
    }
  }
  const fg = rgba(el instanceof SVGElement ? style.fill : style.color).slice();
  fg[3] *= Number(style.opacity);
  const ratio = light(composite(fg,bg))/light(bg);
  const contrast = Math.max(ratio,1/ratio);
  min = Math.min(contrast,min);
  checked++;
  if (contrast<4.5) failures.push([el.localName,el.textContent.slice(0,32),contrast]);
}
if (!labels || labels<pills.length) failures.push(["Missing pill labels",labels,pills.length]);
return {checked,labels,min,failures};
