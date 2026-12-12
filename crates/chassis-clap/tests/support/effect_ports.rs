//! Host-visible routing shared by the conformance and delayed exports at ddda1d7.

use clack_extensions::audio_ports::{
    AudioPortFlags, AudioPortInfoBuffer, AudioPortType, PluginAudioPorts,
};
use clack_host::prelude::*;

pub fn assert_effect_ports(handle: PluginMainThreadHandle<'_>) {
    let ports = handle.get_extension::<PluginAudioPorts>().unwrap();
    assert_eq!(ports.count(&handle, true), 2);
    assert_eq!(ports.count(&handle, false), 1);
    let mut buffer = AudioPortInfoBuffer::new();
    for (input, index, id, pair) in [
        (true, 0, 0, Some(0)),
        (true, 1, 1, None),
        (false, 0, 0, Some(0)),
    ] {
        let port = ports.get(&handle, index, input, &mut buffer).unwrap();
        assert_eq!(port.id, ClapId::new(id));
        assert_eq!(port.channel_count, 2);
        assert_eq!(port.port_type, Some(AudioPortType::STEREO));
        assert_eq!(port.flags.contains(AudioPortFlags::IS_MAIN), index == 0);
        assert_eq!(port.in_place_pair, pair.map(ClapId::new));
    }
}
