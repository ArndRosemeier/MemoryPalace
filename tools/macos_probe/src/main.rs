//! Prints what the GPU offers that the Engine asks for (macOS port assessment).
fn main() {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    for a in instance.enumerate_adapters(wgpu::Backends::all()) {
        let i = a.get_info();
        let f = a.features();
        let l = a.limits();
        println!("adapter: {} ({:?}, {:?}, driver {:?})", i.name, i.backend, i.device_type, i.driver);
        use wgpu::Features as F;
        for (n, x) in [
            ("DEPTH32FLOAT_STENCIL8 (portal stencil)", F::DEPTH32FLOAT_STENCIL8),
            ("TEXTURE_BINDING_ARRAY (material table)", F::TEXTURE_BINDING_ARRAY),
            ("NON_UNIFORM_INDEXING (material table)", F::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING),
            ("PARTIALLY_BOUND_BINDING_ARRAY", F::PARTIALLY_BOUND_BINDING_ARRAY),
            ("MULTI_DRAW_INDIRECT", F::MULTI_DRAW_INDIRECT),
            ("INDIRECT_FIRST_INSTANCE", F::INDIRECT_FIRST_INSTANCE),
            ("MULTI_DRAW_INDIRECT_COUNT (GPU scene counts)", F::MULTI_DRAW_INDIRECT_COUNT),
            ("TEXTURE_COMPRESSION_BC (BC7)", F::TEXTURE_COMPRESSION_BC),
            ("RG11B10UFLOAT_RENDERABLE", F::RG11B10UFLOAT_RENDERABLE),
            ("PIPELINE_CACHE", F::PIPELINE_CACHE),
            ("TIMESTAMP_QUERY", F::TIMESTAMP_QUERY),
        ] {
            println!("  {:<48} {}", n, if f.contains(x) { "yes" } else { "NO" });
        }
        println!("  max_binding_array_elements_per_shader_stage {}", l.max_binding_array_elements_per_shader_stage);
        println!("  max_sampled_textures_per_shader_stage {}", l.max_sampled_textures_per_shader_stage);
        println!("  max_storage_buffers_per_shader_stage {}", l.max_storage_buffers_per_shader_stage);
        println!("  max_texture_dimension_2d {}", l.max_texture_dimension_2d);
    }
}
