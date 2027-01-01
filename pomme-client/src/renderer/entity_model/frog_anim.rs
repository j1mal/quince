//! `FrogAnimation` keyframe tables, converted mechanically from the
//! definitions.

use super::{KfAnim, KfChannel, KfTarget, Kfi, kf};

pub(super) static FROG_CROAK: KfAnim = {
    use Kfi::Lin;
    KfAnim {
        length: 3.0,
        looping: false,
        channels: &[
            KfChannel {
                part: "croaking_body",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.0, 0.0, 0.0, Lin),
                    kf(0.375, 0.0, 0.0, 0.0, Lin),
                    kf(0.4167, 0.0, 0.0, 0.0, Lin),
                    kf(0.4583, 0.0, 1.0, 0.0, Lin),
                    kf(2.9583, 0.0, 1.0, 0.0, Lin),
                    kf(3.0, 0.0, 0.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "croaking_body",
                target: KfTarget::Scale,
                frames: &[
                    kf(0.0, -1.0, -1.0, -1.0, Lin),
                    kf(0.375, -1.0, -1.0, -1.0, Lin),
                    kf(0.4167, 0.0, 0.0, 0.0, Lin),
                    kf(0.4583, 0.0, 0.0, 0.0, Lin),
                    kf(0.5417, 0.3, 1.1, 0.6, Lin),
                    kf(0.625, 0.3, 1.1, 0.6, Lin),
                    kf(0.7083, 0.0, 0.0, 0.0, Lin),
                    kf(2.25, 0.0, 0.0, 0.0, Lin),
                    kf(2.3333, 0.3, 1.1, 0.6, Lin),
                    kf(2.4167, 0.3, 1.1, 0.6, Lin),
                    kf(2.5, 0.0, 0.0, 0.0, Lin),
                    kf(2.5833, 0.0, 0.0, 0.0, Lin),
                    kf(2.6667, 0.3, 1.1, 0.6, Lin),
                    kf(2.875, 0.3, 1.1, 0.6, Lin),
                    kf(2.9583, 0.0, 0.0, 0.0, Lin),
                    kf(3.0, -1.0, -1.0, -1.0, Lin),
                ],
            },
        ],
    }
};

pub(super) static FROG_WALK: KfAnim = {
    use Kfi::Lin;
    KfAnim {
        length: 1.25,
        looping: true,
        channels: &[
            KfChannel {
                part: "left_arm",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, -5.0, 0.0, Lin),
                    kf(0.2917, 7.5, -2.67, -7.5, Lin),
                    kf(0.625, 0.0, 0.0, 0.0, Lin),
                    kf(0.7917, 22.5, 0.0, 0.0, Lin),
                    kf(1.125, -45.0, 0.0, 0.0, Lin),
                    kf(1.25, 0.0, -5.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "left_arm",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.0, 0.1, -2.0, Lin),
                    kf(0.2917, -0.5, -0.25, -0.13, Lin),
                    kf(0.625, -0.5, 0.1, 2.0, Lin),
                    kf(0.9583, 0.5, 1.0, -0.11, Lin),
                    kf(1.25, 0.0, 0.1, -2.0, Lin),
                ],
            },
            KfChannel {
                part: "right_arm",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 0.0, 0.0, Lin),
                    kf(0.125, 22.5, 0.0, 0.0, Lin),
                    kf(0.4583, -45.0, 0.0, 0.0, Lin),
                    kf(0.625, 0.0, 5.0, 0.0, Lin),
                    kf(0.9583, 7.5, 2.33, 7.5, Lin),
                    kf(1.25, 0.0, 0.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "right_arm",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.5, 0.1, 2.0, Lin),
                    kf(0.2917, -0.5, 1.0, 0.12, Lin),
                    kf(0.625, 0.0, 0.1, -2.0, Lin),
                    kf(0.9583, 0.5, -0.25, -0.13, Lin),
                    kf(1.25, 0.5, 0.1, 2.0, Lin),
                ],
            },
            KfChannel {
                part: "left_leg",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 0.0, 0.0, Lin),
                    kf(0.1667, 0.0, 0.0, 0.0, Lin),
                    kf(0.2917, 45.0, 0.0, 0.0, Lin),
                    kf(0.625, -45.0, 0.0, 0.0, Lin),
                    kf(0.7917, 0.0, 0.0, 0.0, Lin),
                    kf(1.25, 0.0, 0.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "left_leg",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.0, 0.1, 1.2, Lin),
                    kf(0.1667, 0.0, 0.1, 2.0, Lin),
                    kf(0.4583, 0.0, 2.0, 1.06, Lin),
                    kf(0.7917, 0.0, 0.1, -1.0, Lin),
                    kf(1.25, 0.0, 0.1, 1.2, Lin),
                ],
            },
            KfChannel {
                part: "right_leg",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, -33.75, 0.0, 0.0, Lin),
                    kf(0.0417, -45.0, 0.0, 0.0, Lin),
                    kf(0.1667, 0.0, 0.0, 0.0, Lin),
                    kf(0.7917, 0.0, 0.0, 0.0, Lin),
                    kf(0.9583, 45.0, 0.0, 0.0, Lin),
                    kf(1.25, -33.75, 0.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "right_leg",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.0, 1.14, 0.11, Lin),
                    kf(0.1667, 0.0, 0.1, -1.0, Lin),
                    kf(0.7917, 0.0, 0.1, 2.0, Lin),
                    kf(1.125, 0.0, 2.0, 0.95, Lin),
                    kf(1.25, 0.0, 1.14, 0.11, Lin),
                ],
            },
            KfChannel {
                part: "body",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 5.0, 0.0, Lin),
                    kf(0.2917, -7.5, 0.33, 7.5, Lin),
                    kf(0.625, 0.0, -5.0, 0.0, Lin),
                    kf(0.9583, -7.5, 0.33, -7.5, Lin),
                    kf(1.25, 0.0, 5.0, 0.0, Lin),
                ],
            },
        ],
    }
};

pub(super) static FROG_JUMP: KfAnim = {
    use Kfi::Lin;
    KfAnim {
        length: 0.5,
        looping: false,
        channels: &[
            KfChannel {
                part: "body",
                target: KfTarget::Rot,
                frames: &[kf(0.0, -22.5, 0.0, 0.0, Lin), kf(0.5, -22.5, 0.0, 0.0, Lin)],
            },
            KfChannel {
                part: "body",
                target: KfTarget::Pos,
                frames: &[kf(0.0, 0.0, 0.0, 0.0, Lin), kf(0.5, 0.0, 0.0, 0.0, Lin)],
            },
            KfChannel {
                part: "left_arm",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, -56.14, 0.0, 0.0, Lin),
                    kf(0.5, -56.14, 0.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "left_arm",
                target: KfTarget::Pos,
                frames: &[kf(0.0, 0.0, 1.0, 0.0, Lin), kf(0.5, 0.0, 1.0, 0.0, Lin)],
            },
            KfChannel {
                part: "right_arm",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, -56.14, 0.0, 0.0, Lin),
                    kf(0.5, -56.14, 0.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "right_arm",
                target: KfTarget::Pos,
                frames: &[kf(0.0, 0.0, 1.0, 0.0, Lin), kf(0.5, 0.0, 1.0, 0.0, Lin)],
            },
            KfChannel {
                part: "left_leg",
                target: KfTarget::Rot,
                frames: &[kf(0.0, 45.0, 0.0, 0.0, Lin), kf(0.5, 45.0, 0.0, 0.0, Lin)],
            },
            KfChannel {
                part: "left_leg",
                target: KfTarget::Pos,
                frames: &[kf(0.0, 0.0, 0.0, 0.0, Lin), kf(0.5, 0.0, 0.0, 0.0, Lin)],
            },
            KfChannel {
                part: "right_leg",
                target: KfTarget::Rot,
                frames: &[kf(0.0, 45.0, 0.0, 0.0, Lin), kf(0.5, 45.0, 0.0, 0.0, Lin)],
            },
            KfChannel {
                part: "right_leg",
                target: KfTarget::Pos,
                frames: &[kf(0.0, 0.0, 0.0, 0.0, Lin), kf(0.5, 0.0, 0.0, 0.0, Lin)],
            },
        ],
    }
};

pub(super) static FROG_TONGUE: KfAnim = {
    use Kfi::Lin;
    KfAnim {
        length: 0.5,
        looping: false,
        channels: &[
            KfChannel {
                part: "head",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 0.0, 0.0, Lin),
                    kf(0.0833, -60.0, 0.0, 0.0, Lin),
                    kf(0.4167, -60.0, 0.0, 0.0, Lin),
                    kf(0.5, 0.0, 0.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "head",
                target: KfTarget::Scale,
                frames: &[
                    kf(0.0, 1.0, 1.0, 1.0, Lin),
                    kf(0.0833, 0.998, 1.0, 1.0, Lin),
                    kf(0.4167, 0.998, 1.0, 1.0, Lin),
                    kf(0.5, 1.0, 1.0, 1.0, Lin),
                ],
            },
            KfChannel {
                part: "tongue",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 0.0, 0.0, Lin),
                    kf(0.0833, 0.0, 0.0, 0.0, Lin),
                    kf(0.4167, -18.0, 0.0, 0.0, Lin),
                    kf(0.5, 0.0, 0.0, 0.0, Lin),
                ],
            },
            KfChannel {
                part: "tongue",
                target: KfTarget::Scale,
                frames: &[
                    kf(0.0833, 0.0, 0.0, 0.0, Lin),
                    kf(0.1667, -0.5, 0.0, 4.0, Lin),
                    kf(0.4167, 0.0, 0.0, 0.0, Lin),
                ],
            },
        ],
    }
};

pub(super) static FROG_SWIM: KfAnim = {
    use Kfi::Cat;
    KfAnim {
        length: 1.04167,
        looping: true,
        channels: &[
            KfChannel {
                part: "body",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 0.0, 0.0, Cat),
                    kf(0.3333, 10.0, 0.0, 0.0, Cat),
                    kf(0.6667, -10.0, 0.0, 0.0, Cat),
                    kf(1.0417, 0.0, 0.0, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "left_arm",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 90.0, 22.5, 0.0, Cat),
                    kf(0.4583, 45.0, 22.5, 0.0, Cat),
                    kf(0.6667, -22.5, -22.5, -22.5, Cat),
                    kf(0.875, -45.0, -22.5, 0.0, Cat),
                    kf(0.9583, 22.5, 0.0, 22.5, Cat),
                    kf(1.0417, 90.0, 22.5, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "left_arm",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.0, -0.64, 2.0, Cat),
                    kf(0.4583, 0.0, -0.64, 0.0, Cat),
                    kf(0.6667, 0.0, 0.0, 0.0, Cat),
                    kf(0.875, 0.0, -0.27, -1.14, Cat),
                    kf(0.9583, 0.0, -1.45, 0.43, Cat),
                    kf(1.0417, 0.0, -0.64, 2.0, Cat),
                ],
            },
            KfChannel {
                part: "right_arm",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 90.0, -22.5, 0.0, Cat),
                    kf(0.4583, 45.0, -22.5, 0.0, Cat),
                    kf(0.6667, -22.5, 22.5, 22.5, Cat),
                    kf(0.875, -45.0, 22.5, 0.0, Cat),
                    kf(0.9583, 22.5, 0.0, -22.5, Cat),
                    kf(1.0417, 90.0, -22.5, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "right_arm",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.0, -0.64, 2.0, Cat),
                    kf(0.4583, 0.0, -0.64, 0.0, Cat),
                    kf(0.6667, 0.0, 0.0, 0.0, Cat),
                    kf(0.875, 0.0, -0.27, -1.14, Cat),
                    kf(0.9583, 0.0, -1.45, 0.43, Cat),
                    kf(1.0417, 0.0, -0.64, 2.0, Cat),
                ],
            },
            KfChannel {
                part: "left_leg",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 90.0, 0.0, 0.0, Cat),
                    kf(0.25, 90.0, 0.0, 0.0, Cat),
                    kf(0.4583, 67.5, -45.0, 0.0, Cat),
                    kf(0.7917, 90.0, 45.0, 0.0, Cat),
                    kf(0.9583, 90.0, 0.0, 0.0, Cat),
                    kf(1.0417, 90.0, 0.0, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "left_leg",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, -2.5, 0.0, 1.0, Cat),
                    kf(0.25, -2.0, 0.0, 1.0, Cat),
                    kf(0.4583, 1.0, -2.0, -1.0, Cat),
                    kf(0.7917, 0.58, 0.0, -2.83, Cat),
                    kf(0.9583, -2.5, 0.0, 1.0, Cat),
                    kf(1.0417, -2.5, 0.0, 1.0, Cat),
                ],
            },
            KfChannel {
                part: "right_leg",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 90.0, 0.0, 0.0, Cat),
                    kf(0.25, 90.0, 0.0, 0.0, Cat),
                    kf(0.4583, 67.5, 45.0, 0.0, Cat),
                    kf(0.7917, 90.0, -45.0, 0.0, Cat),
                    kf(0.9583, 90.0, 0.0, 0.0, Cat),
                    kf(1.0417, 90.0, 0.0, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "right_leg",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 2.5, 0.0, 1.0, Cat),
                    kf(0.25, 2.0, 0.0, 1.0, Cat),
                    kf(0.4583, -1.0, -2.0, -1.0, Cat),
                    kf(0.7917, -0.58, 0.0, -2.83, Cat),
                    kf(0.9583, 2.5, 0.0, 1.0, Cat),
                    kf(1.0417, 2.5, 0.0, 1.0, Cat),
                ],
            },
        ],
    }
};

pub(super) static FROG_IDLE_WATER: KfAnim = {
    use Kfi::Cat;
    KfAnim {
        length: 3.0,
        looping: true,
        channels: &[
            KfChannel {
                part: "body",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 0.0, 0.0, Cat),
                    kf(1.625, -10.0, 0.0, 0.0, Cat),
                    kf(3.0, 0.0, 0.0, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "left_arm",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 0.0, -22.5, Cat),
                    kf(2.2083, 0.0, 0.0, -45.0, Cat),
                    kf(3.0, 0.0, 0.0, -22.5, Cat),
                ],
            },
            KfChannel {
                part: "left_arm",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, -1.0, 0.0, 0.0, Cat),
                    kf(2.2083, -1.0, -0.5, 0.0, Cat),
                    kf(3.0, -1.0, 0.0, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "right_arm",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 0.0, 0.0, 22.5, Cat),
                    kf(2.2083, 0.0, 0.0, 45.0, Cat),
                    kf(3.0, 0.0, 0.0, 22.5, Cat),
                ],
            },
            KfChannel {
                part: "right_arm",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 1.0, 0.0, 0.0, Cat),
                    kf(2.2083, 1.0, -0.5, 0.0, Cat),
                    kf(3.0, 1.0, 0.0, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "left_leg",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 22.5, -22.5, 0.0, Cat),
                    kf(1.0, 22.5, -22.5, -45.0, Cat),
                    kf(3.0, 22.5, -22.5, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "left_leg",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.0, 0.0, 1.0, Cat),
                    kf(1.0, 0.0, -1.0, 1.0, Cat),
                    kf(3.0, 0.0, 0.0, 1.0, Cat),
                ],
            },
            KfChannel {
                part: "right_leg",
                target: KfTarget::Rot,
                frames: &[
                    kf(0.0, 22.5, 22.5, 0.0, Cat),
                    kf(1.0, 22.5, 22.5, 45.0, Cat),
                    kf(3.0, 22.5, 22.5, 0.0, Cat),
                ],
            },
            KfChannel {
                part: "right_leg",
                target: KfTarget::Pos,
                frames: &[
                    kf(0.0, 0.0, 0.0, 1.0, Cat),
                    kf(1.0, 0.0, -1.0, 1.0, Cat),
                    kf(3.0, 0.0, 0.0, 1.0, Cat),
                ],
            },
        ],
    }
};
