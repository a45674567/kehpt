// A strip includes a row of neighbouring pixels on each internal edge.
struct Parameters { width:u32, height:u32, start:u32, rows:u32, gain:f32, detail:f32, filmic:u32, pad:u32 }
@group(0) @binding(0) var<storage,read> inputPixels:array<f32>;
@group(0) @binding(1) var<storage,read_write> outputPixels:array<f32>;
@group(0) @binding(2) var<uniform> p:Parameters;

fn pixel(x:u32,y:u32) -> vec3<f32> {
    let i = (y*p.width+x)*3u;
    return vec3<f32>(inputPixels[i],inputPixels[i+1u],inputPixels[i+2u]);
}
@compute @workgroup_size(16,16)
fn grade(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x >= p.width || id.y >= p.rows {return;}
    let x=id.x;
    let y=id.y+p.start;
    let c=pixel(x,y);
    let avg=(pixel(max(x,1u)-1u,y)+pixel(min(x+1u,p.width-1u),y)+
        pixel(x,max(y,1u)-1u)+pixel(x,min(y+1u,p.height-1u)))*0.25;
    var rgb=max(vec3<f32>(0.0),(c+p.detail*(c-avg))*p.gain);
    if p.filmic!=0u {
        let peak=max(rgb.r,max(rgb.g,rgb.b));
        if peak>0.65 {
            rgb=rgb*((1.0-0.1225/(peak-0.30))/peak);
        }
    }
    let i=(id.y*p.width+x)*3u;
    outputPixels[i]=rgb.r;
    outputPixels[i+1u]=rgb.g;
    outputPixels[i+2u]=rgb.b;
}
